//! Whole encodes with the real tools, through `upscale-cli` as a user runs it. CI installs the
//! tools (`upscale-cli tools --update`) and runs these; locally they use the app's tools folder:
//! `cargo test --release -p upscale-core --test encode -- --ignored`.
//!
//! No graphics card or licence is needed: `fake/topaz.sh` stands in for Topaz (Linux only).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use upscale_core::gpu::{list_gpus, pick_gpu};
use upscale_core::process::SystemRunner;
use upscale_core::tools::{default_tools_dir, set};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .into()
}

/// A tool from the tools folder, as the CLI finds it.
fn tool(name: &str) -> PathBuf {
    let gpu = pick_gpu(&list_gpus(&SystemRunner));
    let (rows, _) = set::inspect(&SystemRunner, &default_tools_dir(), &gpu, None, false);
    rows.into_iter()
        .find(|r| r.name == name && r.ok)
        .and_then(|r| r.path)
        .unwrap_or_else(|| panic!("{name} is missing: run upscale-cli tools --update"))
}

/// One test's folder, with a generated video in it. Removed when the test passes.
struct Bench {
    dir: PathBuf,
    source: PathBuf,
}

impl Bench {
    fn new(name: &str, size: &str, seconds: u32) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("Test Show - S01E01.mkv");
        let made = Command::new(tool("FFmpeg"))
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size={size}:rate=24:duration={seconds}"))
            .args(["-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={seconds}"))
            .args(["-c:v", "libx264", "-preset", "ultrafast"])
            .args(["-pix_fmt", "yuv420p", "-c:a", "flac"])
            .args(["-metadata:s:a:0", "language=jpn"])
            .arg(&source)
            .status()
            .unwrap();
        assert!(made.success(), "making the test video");
        Self { dir, source }
    }

    fn cli(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_upscale-cli"));
        c.arg("run")
            .arg(&self.source)
            .args(args)
            .arg("--out")
            .arg(self.dir.join("out"))
            .arg("--temp")
            .arg(self.dir.join("temp"))
            .env("UPSCALE_SCRIPTS_DIR", repo().join("resources/scripts"));
        c
    }

    /// The finished file: its video's codec, size and frame count, and how many audio tracks.
    fn check(&self, codec_and_size: &str, frames: u64) {
        let out = self.finished().expect("a finished file");
        let probe = |args: &[&str]| {
            let o = Command::new(tool("ffprobe"))
                .args(["-v", "error"])
                .args(args)
                .args(["-of", "csv=p=0"])
                .arg(&out)
                .output()
                .unwrap();
            String::from_utf8(o.stdout).unwrap().trim().to_string()
        };
        let video = probe(&[
            "-count_packets",
            "-select_streams",
            "v",
            "-show_entries",
            "stream=codec_name,width,height,nb_read_packets",
        ]);
        assert_eq!(video, format!("{codec_and_size},{frames}"));
        let audio = probe(&["-select_streams", "a", "-show_entries", "stream=index"]);
        assert!(!audio.is_empty(), "no audio in the finished file");
    }

    fn finished(&self) -> Option<PathBuf> {
        files(&self.dir.join("out"))
            .into_iter()
            .find(|f| f.extension().is_some_and(|e| e == "mkv"))
    }

    fn done_chunks(&self) -> usize {
        files(&self.dir.join("temp"))
            .iter()
            .filter(|f| f.extension().is_some_and(|e| e == "done"))
            .count()
    }

    /// Kills an encode of several chunks once its first is done, then runs it again.
    fn interrupt_and_resume(&self, args: &[&str]) {
        let mut child = self
            .cli(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(self.dir.join("first.log")).unwrap())
            .spawn()
            .unwrap();
        let begun = Instant::now();
        while self.done_chunks() == 0 {
            if let Some(status) = child.try_wait().unwrap() {
                let log = std::fs::read_to_string(self.dir.join("first.log")).unwrap();
                panic!("ended ({status}) before its first chunk was done:\n{log}");
            }
            assert!(begun.elapsed() < Duration::from_secs(900), "no chunk done");
            std::thread::sleep(Duration::from_millis(20));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(self.finished().is_none(), "finished before it was killed");

        let log = passed(&self.cli(args).output().unwrap());
        assert!(
            log.contains("Resuming chunked encode at chunk 2"),
            "didn't resume:\n{log}"
        );
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .flat_map(|e| {
            if e.path().is_dir() {
                files(&e.path())
            } else {
                vec![e.path()]
            }
        })
        .collect()
}

fn text(o: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&o.stderr),
        String::from_utf8_lossy(&o.stdout)
    )
}

fn passed(o: &Output) -> String {
    let log = text(o);
    assert!(o.status.success(), "the encode failed:\n{log}");
    log
}

/// Encode-only, 340 s: two chunks.
#[test]
#[ignore = "needs the tools folder"]
fn a_killed_encode_resumes_at_its_next_chunk() {
    let b = Bench::new("chunks", "320x180", 340);
    b.interrupt_and_resume(&["--profile", "anime-av1", "--set", "Preset=8"]);
    b.check("av1,320,180", 340 * 24);
}

/// A film encoded by HandBrake, 12 minutes: two pieces.
#[test]
#[ignore = "needs HandBrakeCLI"]
fn a_killed_handbrake_film_resumes_at_its_next_piece() {
    let b = Bench::new("handbrake", "320x180", 720);
    b.interrupt_and_resume(&["--profile", "live", "--set", "Preset=8"]);
    b.check("av1,320,180", 720 * 24);
}

#[cfg(target_os = "linux")]
mod topaz {
    use serde_json::json;

    use super::*;

    fn upscale(name: &str, mode: &str) -> (Bench, Output) {
        upscale_of(Bench::new(name, "960x540", 4), mode, 1080)
    }

    fn upscale_of(b: Bench, mode: &str, height: u32) -> (Bench, Output) {
        let c = b.dir.join("prefix/drive_c");
        let (app, models) = (c.join("topaz"), c.join("ProgramData/m"));
        for file in [app.join("ffmpeg.exe"), models.join("auth.tpz")] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        let out = b
            .cli(&["--profile", "anime-topaz", "--set", "Preset=10"])
            .args(["--set", &format!("Height={height}"), "--set"])
            .arg(format!("TopazPath={}", app.display()))
            .env("UPSCALE_WINE", repo().join("core/tests/fake/topaz.sh"))
            .env("TVAI_MODEL_DIR", models)
            .env("FAKE_FFMPEG", tool("FFmpeg"))
            .env("FAKE_TOPAZ", mode)
            .env("FAKE_LOG", b.dir.join("topaz.log"))
            .output()
            .unwrap();
        (b, out)
    }

    #[test]
    #[ignore = "needs the tools folder"]
    fn an_upscale_finishes() {
        let (b, out) = upscale("ok", "ok");
        passed(&out);
        b.check("av1,1920,1080", 4 * 24);
    }

    /// 340 s: two chunks. Topaz for the second starts before the first has ended.
    #[test]
    #[ignore = "needs the tools folder"]
    fn upscaled_chunks_overlap() {
        let (b, out) = upscale_of(Bench::new("overlap", "320x180", 340), "ok", 360);
        passed(&out);
        b.check("av1,640,360", 340 * 24);
        let runs = std::fs::read_to_string(b.dir.join("topaz.log")).unwrap();
        // After the self-test
        let runs: Vec<&str> = runs.lines().skip_while(|l| *l == "start").skip(1).collect();
        assert_eq!(runs, ["start", "start", "end", "end"]);
    }

    /// Values repeat after this many frames, so a frame's can be found again in another chunk.
    const PERIOD: usize = 1900;

    /// Makes the bench's source HEVC with Dolby Vision 8.1 and HDR10+, different on every frame.
    fn add_dynamic_hdr(b: &Bench, frames: usize) {
        let log = upscale_core::log::FileLog::stderr_only();
        let inst = upscale_core::tools::install::Installer {
            runner: &SystemRunner,
            log: &log,
            tools_dir: default_tools_dir(),
            update: false,
            system: false,
            progress: None,
        };
        let dovi = upscale_core::tools::private::init_dovi(&inst).unwrap();
        let plus = upscale_core::tools::private::init_hdr10plus(&inst).unwrap();
        let shots: Vec<_> = (0..frames)
            .map(|i| {
                let level1 = json!({ "min_pq": 0, "max_pq": 2100 + i % PERIOD, "avg_pq": 1000 });
                json!({ "start": i, "duration": 1, "metadata_blocks": [{ "Level1": level1 }] })
            })
            .collect();
        let light = json!({ "max_display_mastering_luminance": 1000,
            "min_display_mastering_luminance": 1, "max_content_light_level": 1000,
            "max_frame_average_light_level": 400 });
        let dv = json!({ "cm_version": "V29", "length": frames, "level6": light, "shots": shots });
        let scenes: Vec<_> = (0..frames)
            .map(|i| {
                json!({
                    "BezierCurveData": { "KneePointX": 0, "KneePointY": 0,
                        "Anchors": [102, 205, 307, 410, 512, 614, 717, 819, 922] },
                    "LuminanceParameters": { "AverageRGB": 500 + i % PERIOD,
                        "LuminanceDistributions": {
                            "DistributionIndex": [1, 5, 10, 25, 50, 75, 90, 95, 99],
                            "DistributionValues": [1, 99, 99, 200, 400, 800, 1600, 3200, 6000] },
                        "MaxScl": [7000, 7000, 7000] },
                    "NumberOfWindows": 1, "TargetedSystemDisplayMaximumLuminance": 400,
                    "SceneFrameIndex": i, "SceneId": 0, "SequenceFrameIndex": i })
            })
            .collect();
        let hdr = json!({ "JSONInfo": { "HDR10plusProfile": "B", "Version": "1.0" },
            "SceneInfo": scenes, "ToolInfo": { "Tool": "test", "Version": "1" },
            "SceneInfoSummary": { "SceneFirstFrameIndex": [0], "SceneFrameNumbers": [frames] } });
        std::fs::write(b.dir.join("dv.json"), dv.to_string()).unwrap();
        std::fs::write(b.dir.join("hdr.json"), hdr.to_string()).unwrap();
        let run = |exe: &Path, args: &str| {
            let o = Command::new(exe)
                .args(args.split(' '))
                .current_dir(&b.dir)
                .output()
                .unwrap();
            assert!(o.status.success(), "{args}:\n{}", text(&o));
        };
        std::fs::rename(&b.source, b.dir.join("sdr.mkv")).unwrap();
        run(
            &tool("FFmpeg"),
            "-v error -y -i sdr.mkv -an -vf format=yuv420p10le -c:v libx265 -preset ultrafast \
             -x265-params log-level=error:repeat-headers=1:colorprim=bt2020:transfer=smpte2084:\
             colormatrix=bt2020nc -f hevc 0.hevc",
        );
        run(&plus, "inject -i 0.hevc -j hdr.json -o 1.hevc");
        run(&dovi, "generate -j dv.json -o dv.rpu");
        run(&dovi, "inject-rpu -i 1.hevc -r dv.rpu -o 2.hevc");
        run(
            &tool("mkvmerge"),
            "-q -o hdr.mkv --default-duration 0:24p 2.hevc -D sdr.mkv",
        );
        std::fs::rename(b.dir.join("hdr.mkv"), &b.source).unwrap();
    }

    /// The T.35 metadata of each frame of an AV1 file from `provider` (3B: Dolby, 3C: HDR10+).
    fn metadata(b: &Bench, provider: u8) -> Vec<Vec<u8>> {
        let ivf = b.dir.join("copy.ivf");
        let ok = Command::new(tool("FFmpeg"))
            .args(["-v", "error", "-y", "-i"])
            .arg(b.finished().unwrap())
            .args(["-map", "0:v:0", "-c", "copy"])
            .arg(&ivf)
            .status()
            .unwrap();
        assert!(ok.success());
        let data = std::fs::read(ivf).unwrap();
        let start = [4, 0xB5, 0x00, provider];
        let (mut at, mut found) = (32, Vec::new());
        while at < data.len() {
            let size = u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
            let unit = &data[at + 12..at + 12 + size];
            let here = unit.windows(4).position(|w| w == start);
            let from = here.unwrap_or_else(|| panic!("frame {} has none", found.len()));
            // Its size is before it, in one byte or two; 2A is a metadata block's first byte
            let len = match unit[from - 2] {
                0x2A => unit[from - 1] as usize,
                low => (low & 0x7F) as usize | (unit[from - 1] as usize) << 7,
            };
            found.push(unit[from..from + len].to_vec());
            at += 12 + size;
        }
        found
    }

    /// Two chunks with Dolby Vision and HDR10+: every frame keeps its own.
    #[test]
    #[ignore = "needs the tools folder"]
    fn dynamic_hdr_stays_with_its_frame() {
        let b = Bench::new("hdr", "320x180", 340);
        let frames = 340 * 24;
        add_dynamic_hdr(&b, frames);
        let (b, out) = upscale_of(b, "ok", 360);
        let log = passed(&out);
        assert!(
            log.contains("Dolby Vision and HDR10+ for every frame"),
            "{log}"
        );
        b.check("av1,640,360", frames as u64);
        // The second chunk starts about here; a frame off would show
        for provider in [0x3B, 0x3C] {
            let m = metadata(&b, provider);
            assert_eq!(m.len(), frames);
            for i in 0..frames - PERIOD {
                assert_eq!(m[i], m[i + PERIOD], "{provider:x}, frame {i}");
            }
            let distinct: std::collections::HashSet<_> = m.iter().collect();
            assert!(
                distinct.len() > PERIOD / 20,
                "{provider:x} differs by frame"
            );
        }
    }

    #[test]
    #[ignore = "needs the tools folder"]
    fn a_black_picture_is_refused() {
        let (b, out) = upscale("black", "black");
        let log = text(&out);
        assert!(!out.status.success(), "a black video passed:\n{log}");
        assert!(b.finished().is_none(), "a black video was kept:\n{log}");
        assert!(log.contains("doesn't match the source"), "{log}");
    }

    #[test]
    #[ignore = "needs the tools folder"]
    fn a_watermark_stops_the_encode() {
        let (b, out) = upscale("watermark", "watermark");
        let log = text(&out);
        assert!(!out.status.success(), "a watermark passed:\n{log}");
        assert!(b.finished().is_none(), "a watermarked video was kept");
        assert!(log.to_lowercase().contains("sign in"), "{log}");
    }
}
