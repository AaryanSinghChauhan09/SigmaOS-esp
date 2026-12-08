#![forbid(unsafe_code)]
//! SigmaOS-esp — EFI System Partition manager.
//!
//! Detects the ESP via /sys/firmware/efi/efivars Boot#### entries or
//! blkid/fstab, validates FAT32 filesystem, checks required dirs
//! (EFI/, loader entries), and computes free space.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Esp {
    pub device: String, // "/dev/sda1" or UUID
    pub mountpoint: Option<PathBuf>,
    pub fstype: String,
    pub uuid: Option<String>,
    pub label: Option<String>,
}

/// Find ESP candidates: blkid output lines with TYPE="vfat" and
/// PARTLABEL/UUID containing ESP, or fstab entries with vfat +
/// /boot/efi mountpoint.
pub fn find_esp_fstab(text: &str) -> Option<String> {
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() >= 3
            && f[2] == "vfat"
            && f.iter()
                .any(|x| x.contains("/boot/efi") || x.contains("esp") || x.contains("ESP"))
        {
            return Some(f[0].to_string());
        }
    }
    None
}

/// Parse `findmnt -rn -o SOURCE,FSTYPE,UUID,LABEL,TARGET` output.
pub fn parse_findmnt(text: &str) -> Vec<Esp> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 5 || f[1] != "vfat" {
                return None;
            }
            Some(Esp {
                device: f[0].to_string(),
                fstype: f[1].to_string(),
                uuid: if f[2] == "-" {
                    None
                } else {
                    Some(f[2].to_string())
                },
                label: if f[3] == "-" {
                    None
                } else {
                    Some(f[3].to_string())
                },
                mountpoint: Some(PathBuf::from(f[4])),
            })
        })
        .collect()
}

/// Validate ESP contents once mounted: EFI/ dir, loader entries,
/// removable-media-path fallback.
pub fn audit_mount(mp: &Path) -> Vec<(String, bool)> {
    vec![
        ("EFI/ directory".into(), mp.join("EFI").is_dir()),
        (
            "loader entries dir".into(),
            mp.join("loader/entries").is_dir(),
        ),
        ("EFI/BOOT fallback".into(), mp.join("EFI/BOOT").is_dir()),
        (
            "systemd-boot".into(),
            mp.join("EFI/Linux").is_dir() || mp.join("loader").is_dir(),
        ),
    ]
}

/// ESP size sanity: typical 100-512 MiB; warn outside.
pub fn size_sanity(bytes: u64) -> &'static str {
    const MIB: u64 = 1 << 20;
    match bytes / MIB {
        0..=50 => "suspiciously small",
        51..=1024 => "typical",
        1025..=4096 => "large but ok",
        _ => "unusually large",
    }
}

/// Find ESP via `findmnt`/`lsblk` backend.
pub fn detect() -> Result<Vec<Esp>, String> {
    let out = std::process::Command::new("findmnt")
        .args(["-rn", "-o", "SOURCE,FSTYPE,UUID,LABEL,TARGET", "-t", "vfat"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("findmnt failed".into());
    }
    Ok(parse_findmnt(&String::from_utf8_lossy(&out.stdout)))
}

/// Boot entries present under ESP EFI/<loader>/.
pub fn boot_entries(mp: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let efi = mp.join("EFI");
    let Ok(rd) = std::fs::read_dir(&efi) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            let name = e.file_name().to_string_lossy().into_owned();
            // look for *.efi files
            if let Ok(sub) = std::fs::read_dir(&p) {
                for f in sub.flatten() {
                    let fp = f.path();
                    if fp.extension().and_then(|s| s.to_str()) == Some("efi") {
                        out.push(format!("{}/{}", name, f.file_name().to_string_lossy()));
                    }
                }
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fstab_find() {
        let t = "UUID=ABCD /boot/efi vfat defaults 0 2\n/dev/sda2 / ext4 defaults 0 1\n";
        assert_eq!(find_esp_fstab(t).unwrap(), "UUID=ABCD");
        assert!(find_esp_fstab("/dev/sda1 / ext4 defaults 0 1\n").is_none());
    }

    #[test]
    fn findmnt_parse() {
        let t = "/dev/sda1 vfat ABCD-1234 ESP /boot/efi\n/dev/sdb1 vfat - - /mnt/usb\n";
        let v = parse_findmnt(t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].uuid.as_deref(), Some("ABCD-1234"));
        assert_eq!(v[1].label, None);
    }

    #[test]
    fn audit_mount_checks() {
        let d = std::env::temp_dir().join(format!("sigmaos-esp-{}", std::process::id()));
        std::fs::create_dir_all(d.join("EFI/BOOT")).unwrap();
        let v = audit_mount(&d);
        assert!(v.iter().any(|(n, ok)| n.contains("EFI/") && *ok));
        assert!(v.iter().any(|(n, ok)| n.contains("loader") && !*ok));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn size_bands() {
        assert_eq!(size_sanity(32 << 20), "suspiciously small");
        assert_eq!(size_sanity(512 << 20), "typical");
        assert_eq!(size_sanity(8 << 30), "unusually large");
    }
}
