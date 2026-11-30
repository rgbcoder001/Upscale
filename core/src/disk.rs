//! Disk space (`Get-FreeSpace`, `Get-SpaceNeeded`).

use std::path::Path;

use crate::plan::{FilePlan, Route};

pub const GB: u64 = 1 << 30;

/// Free space for the drive holding `dir`; `None` when it can't be read (network shares etc.).
pub fn free_space(dir: &Path) -> Option<u64> {
    // The output folder may not exist yet: ask about the nearest folder that does
    let existing = dir.ancestors().find(|d| d.is_dir())?;
    crate::platform::available_space(existing).ok()
}

/// Size of the finished file, on the high side. Upscaled 4K AV1 at CRF 14 runs up to ~2x a
/// 1080p Blu-ray source. HandBrake re-encodes of 4K sources come out smaller than the source:
/// 0.44 to 0.58 of it (audio included) on the first films, so 0.75 leaves room. Tracks only
/// copies the video, so it stays about the source's size.
pub fn output_estimate(source_size: u64, route: Route) -> u64 {
    match route {
        Route::Handbrake => source_size / 4 * 3,
        Route::Tracks => source_size,
        _ => (source_size * 2).max(4 * GB),
    }
}

/// Peak space on the output drive: the video stream and the final MKV exist together at mux
/// time.
pub fn space_needed(source_size: u64, route: Route) -> u64 {
    output_estimate(source_size, route) * 2 + 2 * GB
}

/// Peak space in the temp folder: the EAC3 companions, plus the chunks when the encode is
/// chunked (they and the joined video exist together). HandBrake and unchunked encodes write
/// their video to the output folder.
pub fn temp_needed(p: &FilePlan, chunked: bool) -> u64 {
    let audio: u64 = p
        .tracks
        .iter()
        .flat_map(|t| &t.eac3)
        .map(|e| {
            let kbps: f64 = e.bitrate.trim_end_matches('k').parse().unwrap_or(960.0);
            (kbps * 1000.0 / 8.0 * p.src.duration.max(0.0)) as u64
        })
        .sum();
    let chunks = if chunked {
        output_estimate(p.file.size, p.route)
    } else {
        0
    };
    audio + chunks + GB
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_formula() {
        assert_eq!(
            space_needed(GB, Route::Upscale),
            10 * GB,
            "max(2 GB, 4 GB) x 2 + 2 GB"
        );
        assert_eq!(space_needed(10 * GB, Route::Upscale), 42 * GB);
        assert_eq!(
            space_needed(40 * GB, Route::Handbrake),
            62 * GB,
            "0.75 x 40 x 2 + 2"
        );
        assert_eq!(
            space_needed(40 * GB, Route::Tracks),
            82 * GB,
            "video copied"
        );
    }

    #[test]
    fn free_space_reads_this_drive() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(dir.path()).is_some_and(|f| f > 0));
        // A folder that doesn't exist yet: its nearest existing parent
        assert!(free_space(&dir.path().join("a/b")).is_some());
    }

    #[test]
    fn same_volume_for_folders_on_one_drive() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("out");
        std::fs::create_dir(&a).unwrap();
        assert!(crate::platform::same_volume(
            &a,
            &dir.path().join("not/yet")
        ));
    }
}
