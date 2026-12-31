//! The exact tool versions this release of Upscale installs in the private tools folder
//! (Windows and Linux). Every computer on the same Upscale version gets the same, tested set, and an
//! upstream release can't break a new install. New tool versions come with Upscale updates:
//! when a pin changes, the tool is replaced the next time tools are checked (a batch start or
//! Update tools), and only then.
//!
//! To move a tool to a new version, change its entry here: the name, a URL that stays put (a
//! tagged release, not "latest") and the SHA-256 published with it. BtbN deletes its daily
//! FFmpeg builds after a few weeks but keeps the last build of each month, so FFmpeg is
//! pinned to one of those.
//!
//! Not pinned: MakeMKV (its trial and beta keys need a current version) and the optional
//! deband plugin. Tools from PATH, winget or Homebrew ("Use system tools", and always on
//! macOS) are whatever those install.

use super::fetch::Download;

/// One pinned download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pinned {
    pub name: &'static str,
    pub url: &'static str,
    /// Lowercase hex SHA-256.
    pub sha256: &'static str,
    pub size: u64,
}

impl Pinned {
    pub fn download(&self) -> Download {
        Download {
            name: self.name.into(),
            url: self.url.into(),
            sha256: self.sha256.into(),
            size: Some(self.size),
        }
    }

    /// What a tool's `SOURCE.txt` says when this build is installed.
    pub fn stamp(&self) -> String {
        format!("{} {}", self.name, self.sha256)
    }
}

/// Python 3.12 (python-build-standalone 20261215).
const PYTHON_WINDOWS: Pinned = Pinned {
    name: "cpython-3.12.16+20261215-x86_64-pc-windows-msvc-install_only.tar.gz",
    url: "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.12.16%2B20261215-x86_64-pc-windows-msvc-install_only.tar.gz",
    sha256: "b5bd28026facbca690b9bd546d98e638a1fa9351298de0896f0d31073c4e7a81",
    size: 47_572_318,
};

/// FFmpeg 9.1 with libsvtav1 4.3 (BtbN, the November 2026 month-end build).
const FFMPEG_WINDOWS: Pinned = Pinned {
    name: "ffmpeg-n9.1-70-g8012bd6348-win64-gpl-9.1.zip",
    url: "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-12-31-12-43/ffmpeg-n9.1-70-g8012bd6348-win64-gpl-9.1.zip",
    sha256: "ba936c68e91db64e31774f1f01d91d205dbeb9f9832efd32d587ff6d71af009c",
    size: 205_905_881,
};

/// MKVToolNix 103.0 portable.
const MKVTOOLNIX_WINDOWS: Pinned = Pinned {
    name: "mkvtoolnix-64-bit-103.0.zip",
    url: "https://mkvtoolnix.download/windows/releases/103.0/mkvtoolnix-64-bit-103.0.zip",
    sha256: "c860a10c707cb1ee587d1464f6171842f2ada3bb6f031dfff55fec75542f0417",
    size: 103_859_301,
};

/// HandBrakeCLI 1.12.0. For Linux HandBrake publishes only a Flatpak bundle, and
/// [`HANDBRAKE_CLI`] says where the program is inside it.
pub const HANDBRAKE: Pinned = if cfg!(target_os = "linux") {
    HANDBRAKE_LINUX
} else {
    HANDBRAKE_WINDOWS
};
const HANDBRAKE_LINUX: Pinned = Pinned {
    name: "HandBrake-1.12.0-x86_64.flatpak",
    url: "https://github.com/HandBrake/HandBrake/releases/download/1.12.0/HandBrake-1.12.0-x86_64.flatpak",
    sha256: "8d3e562526c93a5cecb099a6cde0afacc74ce36264cb4b0ac9365842adcd691b",
    size: 33_169_880,
};

/// A file inside a Flatpak bundle. A bundle is a row of xz blocks, and a large file lies whole
/// in one of them.
pub struct Bundled {
    /// Where its xz block starts in the bundle.
    pub block: u64,
    /// Where the file starts in the unpacked block.
    pub start: u64,
    pub size: u64,
    pub sha256: &'static str,
}

/// To find these for a new version: `flatpak build-import-bundle` and `ostree checkout` unpack
/// a bundle; then look for the program's bytes in each unpacked xz block (they start with
/// `FD 37 7A 58 5A 00`).
pub const HANDBRAKE_CLI: Bundled = Bundled {
    block: 16_676_273,
    start: 13,
    size: 64_785_304,
    sha256: "936fac8a933a9999522a32b7e291414aaaa39357a9f1b848d4a1705f67b1ca70",
};

const HANDBRAKE_WINDOWS: Pinned = Pinned {
    name: "HandBrakeCLI-1.12.0-win-x86_64.zip",
    url: "https://github.com/HandBrake/HandBrake/releases/download/1.12.0/HandBrakeCLI-1.12.0-win-x86_64.zip",
    sha256: "1b2e6b7dbd78e434d681a5171f779358ea0b4b73392fc182804c146bd37af4b7",
    size: 27_263_814,
};

const DOVI_WINDOWS: Pinned = Pinned {
    name: "dovi_tool-2.3.5-x86_64-pc-windows-msvc.zip",
    url: "https://github.com/quietvoid/dovi_tool/releases/download/2.3.5/dovi_tool-2.3.5-x86_64-pc-windows-msvc.zip",
    sha256: "244b71cb4cbb589e35afb153828549b5e8b4092f1164a44eda703e1d8db54c87",
    size: 1_363_981,
};
const DOVI_LINUX: Pinned = Pinned {
    name: "dovi_tool-2.3.5-x86_64-unknown-linux-musl.tar.gz",
    url: "https://github.com/quietvoid/dovi_tool/releases/download/2.3.5/dovi_tool-2.3.5-x86_64-unknown-linux-musl.tar.gz",
    sha256: "4b4aec111b84c2784a39468d5c23261a54c3acd33dd6a46bcc1572bc46318f87",
    size: 1_827_920,
};
/// dovi_tool 2.3.5, for upscales with Dolby Vision.
pub const DOVI: Pinned = if LINUX { DOVI_LINUX } else { DOVI_WINDOWS };
const HDR10PLUS_WINDOWS: Pinned = Pinned {
    name: "hdr10plus_tool-1.7.2-x86_64-pc-windows-msvc.zip",
    url: "https://github.com/quietvoid/hdr10plus_tool/releases/download/1.7.2/hdr10plus_tool-1.7.2-x86_64-pc-windows-msvc.zip",
    sha256: "82b2d560073941b14c6511a431f429e33e134e5caefb60d7e8f6f6e6da8e16ba",
    size: 948_827,
};
const HDR10PLUS_LINUX: Pinned = Pinned {
    name: "hdr10plus_tool-1.7.2-x86_64-unknown-linux-musl.tar.gz",
    url: "https://github.com/quietvoid/hdr10plus_tool/releases/download/1.7.2/hdr10plus_tool-1.7.2-x86_64-unknown-linux-musl.tar.gz",
    sha256: "06385f37a639d61ba21d4be3150c863846933bc3b58110e094d8fc8f1c2249f2",
    size: 1_409_913,
};
/// hdr10plus_tool 1.7.2, for upscales with HDR10+.
pub const HDR10PLUS: Pinned = if LINUX {
    HDR10PLUS_LINUX
} else {
    HDR10PLUS_WINDOWS
};

/// 7-Zip 26.07's standalone extractor (for the vs-mlrt archive).
pub const SEVEN_ZIP: Pinned = Pinned {
    name: "7zr.exe",
    url: "https://github.com/ip7z/7zip/releases/download/26.07/7zr.exe",
    sha256: "62eaefc9b69b9e9946438f552ba465521988c10611ed5e703e6bbb15747f2beb",
    size: 601_600,
};

/// The vs-mlrt release.
pub const VS_MLRT_TAG: &str = "v15.16";

/// vs-mlrt's package for NVIDIA cards (TensorRT and CUDA), in two parts.
pub const VS_MLRT_CUDA: &[Pinned] = &[
    Pinned {
        name: "vsmlrt-windows-x64-cuda.v15.16.7z.001",
        url: "https://github.com/AmusementClub/vs-mlrt/releases/download/v15.16/vsmlrt-windows-x64-cuda.v15.16.7z.001",
        sha256: "19959fcd94b17f4f8cc775fd7c2b5bb6ca93d6584e465c22b94591d1576f75fa",
        size: 2_147_483_647,
    },
    Pinned {
        name: "vsmlrt-windows-x64-cuda.v15.16.7z.002",
        url: "https://github.com/AmusementClub/vs-mlrt/releases/download/v15.16/vsmlrt-windows-x64-cuda.v15.16.7z.002",
        sha256: "c2b3e1e313401fdc87963fa5bccf41728a937c8e16420d77cefeb4c1673f06c7",
        size: 1_450_964_812,
    },
];

/// vs-mlrt's package for other graphics cards (NCNN on Vulkan, DirectML).
pub const VS_MLRT_GENERIC_GPU: &[Pinned] = &[Pinned {
    name: "vsmlrt-windows-x64-generic-gpu.v15.16.7z",
    url: "https://github.com/AmusementClub/vs-mlrt/releases/download/v15.16/vsmlrt-windows-x64-generic-gpu.v15.16.7z",
    sha256: "45e432d228d689002cfbedaa20283ffedfc764e9ac77087ffc66c2f0b8df99d6",
    size: 883_570_116,
}];

/// The vs-mlrt package for a flavour (`GpuChoice::mlrt_flavor`): `cuda` or `generic-gpu`.
pub fn vs_mlrt(flavor: &str) -> Option<&'static [Pinned]> {
    match flavor {
        "cuda" => Some(VS_MLRT_CUDA),
        "generic-gpu" => Some(VS_MLRT_GENERIC_GPU),
        _ => None,
    }
}

/// One pinned Python wheel: name, version and the SHA-256 of its wheel for this OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wheel {
    pub name: &'static str,
    pub version: &'static str,
    pub sha256: &'static str,
}

/// VapourSynth and the plugins `upscale.vpy` needs, for everything but vs-mlrt.
const VS_WHEELS_WINDOWS: &[Wheel] = &[
    Wheel {
        name: "vapoursynth",
        version: "83",
        sha256: "3993521487a7eb370b876f275348ad568afaffbb6797d7e1625678f872bcbc84",
    },
    Wheel {
        name: "vapoursynth-bestsource",
        version: "23",
        sha256: "b9fe5a88aa0e6501e45320049f9cf8d2d6978e77d8e75ee84ea6090e9ecca2fa",
    },
    Wheel {
        name: "vapoursynth-vivtc",
        version: "2.0",
        sha256: "554355240ac9ceb15711b387010ec5d025877beca2d9a8e85a3f392e42a96919",
    },
    Wheel {
        name: "vapoursynth-descale",
        version: "12",
        sha256: "a0b258a281f6f110a450396194d44bc00b77d2395392f9d1fbee832dfdb5c0de",
    },
    Wheel {
        name: "vapoursynth-mvtools",
        version: "29",
        sha256: "d64d6525d88ce52572f93e04598083c7cff2a92bf6bc269168130fd7a5227746",
    },
    Wheel {
        name: "vapoursynth-akarin",
        version: "1.5.0",
        sha256: "66ba011c36f2c0a630c6a6662a40ca62d992b266ea36a0c1bf3c988e1738d7ae",
    },
];

/// The set vs-mlrt runs with (Windows), in a Python of its own. vs-mlrt's plugins use
/// VapourSynth's API 3, which R80 removed, and its author doesn't plan to change that
/// (github.com/AmusementClub/vs-mlrt/issues/171). BestSource 22 and later need R80.
pub const VS_WHEELS_MLRT: &[Wheel] = &[
    Wheel {
        name: "vapoursynth",
        version: "79",
        sha256: "643d9708df7e98807a66d4e8804e2e9a1380af22bea2873387d8af103e69aa5b",
    },
    Wheel {
        name: "vapoursynth-bestsource",
        version: "21.0",
        sha256: "f1003f5e610acc80ae1bd23752ba182455f807922c83db9958a299991f272ea4",
    },
    Wheel {
        name: "vapoursynth-vivtc",
        version: "2.0",
        sha256: "554355240ac9ceb15711b387010ec5d025877beca2d9a8e85a3f392e42a96919",
    },
    Wheel {
        name: "vapoursynth-descale",
        version: "12",
        sha256: "a0b258a281f6f110a450396194d44bc00b77d2395392f9d1fbee832dfdb5c0de",
    },
    Wheel {
        name: "vapoursynth-mvtools",
        version: "29",
        sha256: "d64d6525d88ce52572f93e04598083c7cff2a92bf6bc269168130fd7a5227746",
    },
    Wheel {
        name: "vapoursynth-akarin",
        version: "1.5.0",
        sha256: "66ba011c36f2c0a630c6a6662a40ca62d992b266ea36a0c1bf3c988e1738d7ae",
    },
];

const PYTHON_LINUX: Pinned = Pinned {
    name: "cpython-3.12.16+20261215-x86_64-unknown-linux-gnu-install_only.tar.gz",
    url: "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.12.16%2B20261215-x86_64-unknown-linux-gnu-install_only.tar.gz",
    sha256: "bcf13b51a5db1de95ae4e72498c0d46f14dd79a7fee55b58cb7f4166687b9093",
    size: 59_846_364,
};

const FFMPEG_LINUX: Pinned = Pinned {
    name: "ffmpeg-n9.1-70-g8012bd6348-linux64-gpl-9.1.tar.xz",
    url: "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-12-31-12-43/ffmpeg-n9.1-70-g8012bd6348-linux64-gpl-9.1.tar.xz",
    sha256: "ccf33a202987e869a76ae369baf12e5d98d4f585086f460f8980ce51e51e9943",
    size: 65_142_508,
};

/// An AppImage, unpacked on install. MKVToolNix publishes no hash for it: this is the file as
/// downloaded from mkvtoolnix.download on 2026-12-30.
const MKVTOOLNIX_LINUX: Pinned = Pinned {
    name: "MKVToolNix_GUI-103.0-x86_64.AppImage",
    url: "https://mkvtoolnix.download/appimage/MKVToolNix_GUI-103.0-x86_64.AppImage",
    sha256: "fefc571382f090d65b1038ba36383222167d248ff9c9a54f6678aa21182a03ee",
    size: 62_758_888,
};

const LINUX: bool = cfg!(target_os = "linux");

/// Python 3.12 for this OS.
pub const PYTHON: Pinned = if LINUX { PYTHON_LINUX } else { PYTHON_WINDOWS };
/// FFmpeg with libsvtav1 for this OS.
pub const FFMPEG: Pinned = if LINUX { FFMPEG_LINUX } else { FFMPEG_WINDOWS };
/// MKVToolNix for this OS.
pub const MKVTOOLNIX: Pinned = if LINUX {
    MKVTOOLNIX_LINUX
} else {
    MKVTOOLNIX_WINDOWS
};
/// VapourSynth and its plugins for this OS.
pub const VS_WHEELS: &[Wheel] = if LINUX {
    VS_WHEELS_LINUX
} else {
    VS_WHEELS_WINDOWS
};

/// The same versions as [`VS_WHEELS_WINDOWS`], from PyPI's manylinux wheels.
const VS_WHEELS_LINUX: &[Wheel] = &[
    Wheel {
        name: "vapoursynth",
        version: "83",
        sha256: "e3ec2ab4dbd6cec0829623a777ea4342111ca91ee8bdaf51db3b954a8263479f",
    },
    Wheel {
        name: "vapoursynth-bestsource",
        version: "23",
        sha256: "d0ba517360a1ebc2135de18a31e3be52c04d29b139c0a7a3d2e4eb89d790b0ad",
    },
    Wheel {
        name: "vapoursynth-vivtc",
        version: "2.0",
        sha256: "ec5472da5a83253520cfa8f50975ddd3c6e368f2ded43e6e056acb48a10c3ce5",
    },
    Wheel {
        name: "vapoursynth-descale",
        version: "12",
        sha256: "9969dca2a6feb7cd5ff2b60e9198aa529f3db02f49d5c88556b3fbcaa822f05d",
    },
    Wheel {
        name: "vapoursynth-mvtools",
        version: "29",
        sha256: "ceee185fe4a6fd4058612823bfb93c4c64e981d661248108de99a6560553bc2a",
    },
    Wheel {
        name: "vapoursynth-akarin",
        version: "1.5.0",
        sha256: "3e4473096d4fce9426e40ef7451e87bc96724c24982c82c7f9a268c3f1f875b8",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Pinned> {
        let mut v = vec![
            PYTHON_WINDOWS,
            PYTHON_LINUX,
            FFMPEG_WINDOWS,
            FFMPEG_LINUX,
            MKVTOOLNIX_WINDOWS,
            MKVTOOLNIX_LINUX,
            HANDBRAKE_WINDOWS,
            HANDBRAKE_LINUX,
            SEVEN_ZIP,
            DOVI_WINDOWS,
            DOVI_LINUX,
            HDR10PLUS_WINDOWS,
            HDR10PLUS_LINUX,
        ];
        v.extend_from_slice(VS_MLRT_CUDA);
        v.extend_from_slice(VS_MLRT_GENERIC_GPU);
        v
    }

    #[test]
    fn every_pin_is_a_fixed_checked_download() {
        for p in all() {
            assert!(crate::tools::fetch::is_sha256(p.sha256), "{}", p.name);
            assert_eq!(p.sha256, p.sha256.to_ascii_lowercase(), "{}", p.name);
            assert!(p.size > 0, "{}", p.name);
            assert!(p.url.starts_with("https://"), "{}", p.name);
            assert!(
                !p.url.contains("/latest"),
                "{}: a pin must not follow the newest release",
                p.name
            );
            let file = p.url.rsplit('/').next().unwrap().replace("%2B", "+");
            assert_eq!(file, p.name, "the URL downloads the named file");
        }
        for w in VS_WHEELS_WINDOWS
            .iter()
            .chain(VS_WHEELS_LINUX)
            .chain(VS_WHEELS_MLRT)
        {
            assert!(crate::tools::fetch::is_sha256(w.sha256), "{}", w.name);
        }
        assert!(
            VS_MLRT_CUDA
                .iter()
                .chain(VS_MLRT_GENERIC_GPU)
                .all(|p| p.url.contains(&format!("/{VS_MLRT_TAG}/")))
        );
    }

    #[test]
    fn every_gpu_has_a_vs_mlrt_package() {
        for gpu in [true, false] {
            let choice = crate::gpu::GpuChoice {
                nvidia: gpu,
                ..Default::default()
            };
            assert!(vs_mlrt(choice.mlrt_flavor()).is_some());
        }
        assert_eq!(vs_mlrt("vk"), None);
    }

    #[test]
    fn wheels_cover_the_scripts_packages() {
        let names: Vec<&str> = crate::tools::vapoursynth::VS_PACKAGES
            .iter()
            .map(|p| p.split(['=', '<']).next().unwrap())
            .collect();
        use crate::tools::vapoursynth::VsEnv;
        for env in [VsEnv::Main, VsEnv::Mlrt] {
            let wheels = env.wheels();
            assert_eq!(wheels.iter().map(|w| w.name).collect::<Vec<_>>(), names);
            assert_eq!(wheels[0].version, env.release().to_string());
        }
        // API 3 is gone from R80 on, and BestSource 22 needs R80
        assert_eq!(
            (VS_WHEELS_MLRT[0].version, VS_WHEELS_MLRT[1].version),
            ("79", "21.0")
        );
        let versions = |w: &[Wheel]| w.iter().map(|w| (w.name, w.version)).collect::<Vec<_>>();
        assert_eq!(versions(VS_WHEELS_WINDOWS), versions(VS_WHEELS_LINUX));
    }
}
