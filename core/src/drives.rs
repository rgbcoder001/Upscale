//! Finding a Blu-ray or DVD in a drive. Cheap file-system checks
//! only; MakeMKV reads a disc once it shows up.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::process::Runner;

/// A mounted disc and how MakeMKV opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscVolume {
    pub path: PathBuf,
    /// The volume label (`SAMPLE_MOVIE`).
    pub label: String,
    /// MakeMKV's source for the drive: `dev:/dev/rdisk8` (macOS), `dev:D:` (Windows),
    /// `dev:/dev/sr0` (Linux).
    pub source: String,
}

/// A Blu-ray (`BDMV`) or DVD (`VIDEO_TS`) at the top of `root`.
pub fn is_video_disc(root: &Path) -> bool {
    root.join("BDMV").is_dir() || root.join("VIDEO_TS").is_dir()
}

/// `DeviceNode` from `diskutil info -plist` (`/dev/disk8`).
pub fn device_node(plist: &str) -> Option<String> {
    let after = plist.split("<key>DeviceNode</key>").nth(1)?;
    let value = after.split("<string>").nth(1)?.split("</string>").next()?;
    Some(value.trim().to_string()).filter(|v| v.starts_with("/dev/"))
}

/// MakeMKV's source for a macOS device: the raw node (`/dev/disk8` → `dev:/dev/rdisk8`), as
/// MakeMKV lists drives.
pub fn mac_source(device: &str) -> String {
    format!("dev:{}", device.replacen("/dev/disk", "/dev/rdisk", 1))
}

pub fn diskutil_args(volume: &Path) -> Vec<OsString> {
    vec!["info".into(), "-plist".into(), volume.into()]
}

/// Whether `root` (`D:\`) is a CD/DVD/Blu-ray drive, real or virtual. Asked before anything is
/// read from the drive, so the watch never touches network shares or wakes sleeping disks.
#[cfg(windows)]
fn is_optical_drive(root: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_CDROM: u32 = 5;
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` is a NUL-terminated path that outlives the call.
    unsafe { GetDriveTypeW(wide.as_ptr()) == DRIVE_CDROM }
}

#[cfg(not(windows))]
fn is_optical_drive(_root: &Path) -> bool {
    true
}

/// Optical drives in `/proc/mounts`: (device, mount point). The kernel writes spaces, tabs and
/// backslashes in paths as octal (`\040`).
pub fn optical_mounts(mounts: &str) -> Vec<(String, PathBuf)> {
    mounts
        .lines()
        .filter_map(|l| {
            let mut fields = l.split(' ');
            let (device, at) = (fields.next()?, fields.next()?);
            let at = at
                .replace("\\040", " ")
                .replace("\\011", "\t")
                .replace("\\134", "\\");
            device
                .starts_with("/dev/sr")
                .then(|| (device.to_string(), PathBuf::from(at)))
        })
        .collect()
}

/// The video discs mounted right now.
pub fn video_discs(runner: &dyn Runner) -> Vec<DiscVolume> {
    if cfg!(target_os = "linux") {
        let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
        return optical_mounts(&mounts)
            .into_iter()
            .filter(|(_, at)| is_video_disc(at))
            .map(|(device, path)| DiscVolume {
                label: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| device.clone()),
                source: format!("dev:{device}"),
                path,
            })
            .collect();
    }
    if cfg!(windows) {
        return ('D'..='Z')
            .map(|l| PathBuf::from(format!("{l}:\\")))
            .filter(|root| is_optical_drive(root) && is_video_disc(root))
            .map(|root| {
                let letter = root.to_string_lossy().trim_end_matches('\\').to_string();
                DiscVolume {
                    label: letter.clone(),
                    source: format!("dev:{letter}"),
                    path: root,
                }
            })
            .collect();
    }
    let Ok(entries) = std::fs::read_dir("/Volumes") else {
        return Vec::new();
    };
    entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| is_video_disc(p))
        .filter_map(|path| {
            let out = runner
                .output(Path::new("/usr/sbin/diskutil"), &diskutil_args(&path))
                .ok()?;
            let device = device_node(&out.stdout)?;
            Some(DiscVolume {
                label: path.file_name()?.to_string_lossy().into_owned(),
                source: mac_source(&device),
                path,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_from_diskutil() {
        let plist = "<dict>\n\t<key>DeviceIdentifier</key>\n\t<string>disk8</string>\n\t<key>DeviceNode</key>\n\t<string>/dev/disk8</string>\n</dict>";
        assert_eq!(device_node(plist).as_deref(), Some("/dev/disk8"));
        assert_eq!(mac_source("/dev/disk8"), "dev:/dev/rdisk8");
        assert_eq!(device_node("<dict></dict>"), None);
    }

    #[test]
    fn linux_optical_drives() {
        let mounts =
            "/dev/nvme0n1p2 / btrfs rw 0 0\n/dev/sr0 /run/media/me/SAMPLE\\040MOVIE udf ro 0 0\n";
        assert_eq!(
            optical_mounts(mounts),
            [(
                "/dev/sr0".to_string(),
                PathBuf::from("/run/media/me/SAMPLE MOVIE")
            )]
        );
        assert_eq!(
            crate::rip::eject_device("dev:/dev/sr0").as_deref(),
            Some("/dev/sr0")
        );
    }

    #[test]
    fn blu_ray_and_dvd_folders() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_video_disc(dir.path()));
        std::fs::create_dir(dir.path().join("BDMV")).unwrap();
        assert!(is_video_disc(dir.path()));
        let dvd = tempfile::tempdir().unwrap();
        std::fs::create_dir(dvd.path().join("VIDEO_TS")).unwrap();
        assert!(is_video_disc(dvd.path()));
    }
}
