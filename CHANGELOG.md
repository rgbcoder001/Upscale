# Changelog

Every Upscale release, newest first. Each section is the release's notes from `.github/release-notes/`, as shown on GitHub and in the app's update banner.

## v0.16.1

**Newer FFmpeg and SVT-AV1.** Files come out about 2% smaller at the same quality and speed. Nothing else changes from 0.16.0.

**Windows: ready.** **macOS (Apple Silicon): ready.** **Linux (x86_64): ready.**

#### Tools

- **SVT-AV1 4.3.1**, with the fixes made since. Measured on three clips from open films at 720p, 1080p and 4K, with Upscale's own settings: about 2% smaller each time, with the same VMAF and XPSNR.
- **FFmpeg 9.1, build of 31 December 2026**, with a month of fixes, some of them for reading HEVC and writing AV1.
- They replace the old ones the next time tools are checked, when a batch starts or with Update tools. On macOS both come from Homebrew, as before.

## v0.16.0

**Upscale now keeps Dolby Vision and HDR10+ through a 4K upscale, and can work by itself.** Pick a quality instead of a CRF, let a folder fill the queue, and see how long everything will take before you start.

**Windows: ready.** **macOS (Apple Silicon): ready.** **Linux (x86_64): ready.**

#### Quality

- **Quality target.** In the Add sheet's options, give a VMAF score instead of a CRF. Upscale encodes samples of the show at a few CRFs, uses the highest that reaches the score, and keeps it for every episode of that show. The usual CRF 16 scores about 97. HDR and HandBrake files keep the CRF.
- **Dolby Vision and HDR10+ are upscaled too** (Windows and Linux). 1080p HEVC with Dolby Vision profile 7 or 8, or with HDR10+, now goes to 4K with Topaz, and each frame keeps its own information. Dolby Vision profile 5 still stays at its own size.
- **Compare Proteus settings in motion.** Besides one frame, the comparison can play a moment of the video with each setting, to see flicker and crawling lines.

#### Queue

- **Watch folder** (Settings → Watch folder). New videos in it are queued once they've finished copying, with the Proteus preset saved for their show. The queue can start by itself for them. Videos already in the folder are left alone.
- **Time and size before you start.** Waiting files show about how long they'll take, and the queue shows the total. The first guess comes from the speed test, later ones from files finished on this computer. Sizes appear once files like them have been encoded.

#### Speed

- **No pause between pieces.** The next piece of an upscale starts while the last one finishes. It used to stand still for about 5 seconds each time.
- **Two Proteus at once**, for very fast graphics cards (Settings → Speed). The speed test tries it and suggests it only if it helps.
- **SVT-AV1 4.3** encodes 2 to 7% faster at the same size and quality.

#### Fixes and tools

- **Lost Dolby Vision or HDR10+ is noticed.** If a finished file lacks what its source had, the queue says so and the original is never deleted or replaced.
- **HandBrake's own build on Linux.** Upscale now downloads it for 4K films, because Arch's HandBrake 1.12 package drops Dolby Vision. On systems too old to run it, the distribution's HandBrake is used, as before.
- **Much less memory while analysing 1080p anime**: about 1.6 GB instead of 8 GB.
- VapourSynth R83, BestSource 23, HandBrake 1.12, 7-Zip 26.07 and FFmpeg 9.1. Real-CUGAN on Windows keeps VapourSynth R79, the newest it works with.
- `upscale-cli testset` measures Proteus settings on your own clips.

#### Coming from 0.13

0.14 and 0.15 weren't released on their own, so this version brings their changes too. The [changelog](https://github.com/rgbcoder001/Upscale/blob/main/CHANGELOG.md) has them in full.

- **Linux (0.14).** An AppImage, with Topaz Proteus running through Wine. Set Topaz up from Settings → Topaz Video AI, with your own licence.
- **Anime (Topaz) always uses Proteus (0.14)**, SD included, also for jobs already in the queue. `{"AutoPick": true}` in a job's Advanced settings brings back the choice per show.
- **Colours match the source (0.14).** Reds and greens came out slightly off when FFmpeg did the AV1 encoding.
- **Every encode's picture is checked (0.15)** against the source, and Topaz watermarks stop the encode.
- **Proteus sliders, presets and a comparison on one frame (0.15).**
- **1080p HDR10 and HLG are upscaled to 4K (0.15)** and stay HDR.
- **Films encoded with HandBrake resume (0.15)** after a crash or a restart.

## v0.15.0

**Upscale now checks the picture of every encode, and gives you Proteus's real controls.** It also upscales HDR10, resumes films, times your computer and sets up Topaz on Linux from Settings.

**Windows: ready.** **macOS (Apple Silicon): ready.** **Linux (x86_64): ready.**

#### Proteus

- **Sliders instead of a text field.** The Add sheet has Topaz's own controls: compression, detail, sharpening, noise, halos, anti-aliasing and how much of the original to keep.
- **Presets.** Save settings under a name. A preset named like a show is picked by itself when you add that show.
- **Compare on a frame.** Upscales one frame with up to three settings, about 10 seconds each, and switches between them in place.

#### Checks

- **The picture is compared with the source.** Until now Upscale checked the length and frame count, so a black or scrambled picture could pass. Sample frames of each chunk are now compared before it counts as done. For a video that looks right but is refused, put `{"PictureCheck": false}` in Advanced settings.
- **Watermarks are watched for in every file**, not only in the self-test. If Topaz signs itself out during a batch, the encode stops within seconds.

#### Encoding

- **1080p HDR10 and HLG are upscaled to 4K with Topaz and stay HDR.** Dolby Vision and HDR10+ files are still encoded at their own size.
- **Films resume.** Files encoded with HandBrake are now done in pieces of about 10 minutes, so closing the app or a crash loses only the piece in progress.
- **Speed test** (Settings → Speed): times Proteus, AV1 and both together, and suggests an AV1 preset for this computer. Also `upscale-cli speed`.

#### Setup

- **Linux: Topaz is set up from Settings → Topaz Video AI.** No terminal needed. The same place opens Topaz to sign in again.
- **The separate `upscale-cli` downloads work on their own.** They were missing their `scripts` folder. The Windows one is now a zip.

## v0.14.0

**Upscale now runs on Linux, with Topaz Proteus.** The Windows build of Topaz Video AI 7.1.5 runs under Wine, set up by one script. Anime (Topaz) now uses Proteus for every source.

**Windows: ready.** **macOS (Apple Silicon): ready.** **Linux (x86_64): new.**

#### Linux

- **An AppImage and `upscale-cli`.** Upscale downloads its own FFmpeg, MKVToolNix, Python and VapourSynth, checked against SHA-256 and without root, as on Windows.
- **Topaz through Wine.** Run `setup-topaz.sh` once: it downloads Topaz Video AI 7.1.5 and a Wine build, installs both in Upscale's own folder, and opens Topaz for you to sign in with your own licence.
- **No watermarked encodes.** Topaz without a sign-in still runs but watermarks every frame, so Upscale stops with an error instead.
- **Slower than on Windows.** Topaz runs through DirectML; its faster TensorRT engine doesn't start under this Wine.
- **Not on Linux:** the vs-mlrt profile. MakeMKV (ripping) and HandBrakeCLI (4K sources) come from your distribution.

The steps are in the [README](https://github.com/rgbcoder001/Upscale/blob/main/README.md#prerequisites-linux-x86_64).

#### Proteus for every source

- **Anime (Topaz) always uses Proteus**, SD included. The per-show choice from 0.13 (Real-ESRGAN for clean SD, Iris for poor SD) is off by default, also for jobs already in the queue, and the Add sheet's Upscaler menu is gone.
- To get the per-show choice back for a job, put `{"AutoPick": true}` in its Advanced settings.

#### Fixes

- **Colours match the source.** When FFmpeg did the AV1 encoding, it took the upscaled frames for old SD colours and converted them once more, so reds and greens came out slightly off. This affects earlier versions too, wherever the log's encoder line says ffmpeg. Unfinished chunked encodes start over, so a file never mixes both.
- **A credits-only subtitle track is never the default.** Some DVDs carry the opening and ending staff credits as their own English track ahead of the full one; Auto made it the default. It is now kept and named `English Credits`, and the full subtitles are the default.
- **Signs tracks are told apart on DVD rips too.** Without size tags, Auto now compares how many subtitles each track holds.

## v0.13.0

**Better upscales for SD cartoons and anime, picked for you per show.** Upscale now checks two episodes of each show and chooses the upscaler that suits its source: Real-ESRGAN + waifu2x for clean DVDs, Topaz Iris for web rips, low-bitrate encodes and tape masters. SD and 720p sources go to 1080p.

**Windows: ready.** **macOS (Apple Silicon): ready.** On macOS, Auto chooses between the Topaz models (Real-ESRGAN needs vs-mlrt, which is Windows only).

The tests behind these choices are written up in [docs/research/sd-upscaler-selection.md](https://github.com/rgbcoder001/Upscale/blob/main/docs/research/sd-upscaler-selection.md).

#### Auto upscaler per show (Anime (Topaz) profile)

- **One upscaler per show.** Before a season (or a single file) is planned, two of its episodes are checked, a third and two thirds of the way in. Every episode of the show then uses the same upscaler, and the choice is kept if the app restarts.
- **Clean SD (DVDs and good encodes): Real-ESRGAN + 30% waifu2x.** Sharp, keeps the line colour and some grain.
- **Poor SD: Topaz Iris.** Low bitrate for the codec, a very small picture, or a tape master (found by its colour detail: dot crawl and colour bleed). Real-ESRGAN turns these sources' blur into heavy outlines; Iris cleans them.
- **720p and up:** the profile's Topaz Proteus, as before.
- **The plan says what was picked and why**, e.g. `Picked: Topaz Iris [tape-sourced picture …]`.
- **To choose yourself**, use the Add sheet's new **Upscaler** menu: Auto, Topaz Proteus or Topaz Iris. Auto's known misses in the tests: a soft DVD and a 720p VHS transfer, both better with Iris.

#### 1080p for small sources

- **SD and 720p sources now go to 1080p** unless you set Output size. On a 4K TV, 4K upscales of these looked the same as 1080p, but took about 3.5 times as long and 2.5 times the space.
- Output size has a new **Auto** choice (the default). 2160p and 1080p still apply to every source when chosen.

#### Fixes

- **4× models no longer run a second, wasted pass** on SD sources going to 2160p (about 25% faster).
- **10-bit telecined sources** (e.g. some AV1 DVD encodes) no longer fail inverse telecine.
- **Pictures whose size isn't a multiple of 4** (e.g. 708×470) no longer crash Real-CUGAN and waifu2x.
- **Audio track names can keep the source's own title**, so two English dubs stay tellable apart (`KeepAudioTitles`).

## v0.12.0

**Seasons are grouped in the queue.** Episodes of a show are kept together in episode order under a header you can fold, and a whole season moves as one: with its buttons or by dragging its header.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### Seasons in the queue

- **Episodes are found by their names**: `Show S01E02`, `Show.S01E02`, `Show - S01E02 Title` all work. Spacing, dots and case don't matter, so `Strike the Blood - S01E12` and `Strike.the.Blood.S01E03` are one season.
- **A season is kept together and in episode order.** When episodes are added or ripped, they join the rest of their season where its first episode is, sorted by episode. Films and other files keep their place.
- **When a show has more than one season in the queue, each season gets its own group** (`Loki · Season 1`, `Loki · Season 2`). A show with one season is just called by its name.
- **The queue you have is arranged once** when 0.12 first starts, so seasons already queued are gathered too. After that, the order you set is kept.

#### Group headers

- **Fold and unfold** a season by clicking its header. Folded seasons stay folded when the app restarts.
- **The header shows how far the season is**: `3 of 12 done · 1 failed`, and the episode that's encoding or ripping with its progress.
- Inside a group the show isn't repeated: rows read `S02E01 - Mutant Battle Arena.mkv`.
- **Right-click a header** to select all its episodes and use the row menu on them (Retry, Remove, Edit options…).

#### Moving a whole season

- **Move to top, up, down and bottom on the header** move every episode of the season together. Up and down step over a whole neighbouring season, not a single episode.
- **Drag a season by its header's handle.** It drops between other groups, never in the middle of another season. A folded season stays folded after it moves.
- Single episodes can still be moved and dragged on their own, as before.

#### Files

- `Upscale_0.12.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.12.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.12.0_aarch64.app.tar.gz`: used by the in-app updater.

## v0.11.0

**Cover art is removed from finished files, and Tracks only can rebuild DD+.** Some MKVs carry cover pictures that Windows and players show instead of the video; those are now left out. A new Tracks only option makes the DD+ track again from the lossless track, so files made by an older version get the current DD+ encode without encoding the video again.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### Rebuild DD+ from the lossless track

- **A new option under Tracks only** in the Add sheet. When a file already has a DD+ track and still has the lossless track it came from (TrueHD, Atmos too, DTS-HD MA, FLAC or PCM), a new DD+ 5.1 is made from the lossless track and the old DD+ track is dropped.
- **Files from earlier versions catch up**: DD+ from 7.1 TrueHD uses the track's own 5.1 mix (0.10.4), and a DTS copy of a DTS-HD MA track no longer gets a second DD+ (0.10.7).
- **DD+ with Dolby Atmos is never replaced.** A rebuilt DD+ is plain 5.1, so a language whose DD+ carries Atmos (as streaming releases often do) is left exactly as it is.
- **Left as it is**: a language with no lossless track keeps its DD+ (for example after Drop lossless), DD+ made from plain DTS stays, and commentary isn't touched.
- The plan and the log say what's replaced: `drop #3 E-AC-3 [eng] English - DD+ 5.1 (made again from the lossless track)`.

#### Cover art is dropped

- **Picture attachments are left out** of every file Upscale makes: JPEG, PNG, WebP, BMP and GIF, found by their type or, when that's missing, their file name. Windows Explorer, its details pane and players then show the video itself.
- **Fonts are kept.** Anime releases attach the fonts their styled subtitles need, and those still come along.
- The plan and the log list what's dropped: `Pictures: drop cover.jpg, cover_land.jpg (cover art)`.
- Rips from MakeMKV don't contain cover art, so this matters for files that came from elsewhere. Running Tracks only on a finished file removes its pictures.

#### Files

- `Upscale_0.11.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.11.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.11.0_aarch64.app.tar.gz`: used by the in-app updater.

## v0.10.7

**One DD+ track when a Blu-ray has both DTS-HD MA and a DTS copy of it.** Many Blu-rays carry the same mix twice: lossless DTS-HD Master Audio, and a plain DTS version for older players. Upscale made a DD+ track from each, so the file had two identical DD+ tracks. The plain DTS copy is now dropped, and the one DD+ track is made from the lossless track.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### What changes

- **A plain DTS track that repeats a lossless track is dropped**, with no DD+ made from it. It counts as a copy when it's in the same language as a kept DTS-HD MA, TrueHD (Atmos too), FLAC or PCM track, neither is commentary, and both have the same channels or both are 5.1 or more.
- **The lossless track is kept as before**, with its DD+ 5.1 companion as the default. With Drop lossless on, only the DD+ track remains.
- The plan and the log say why: `drop #2 DTS [eng] Surround 5.1 (lossy copy of the lossless track)`.

#### What stays

- A DTS track in another language, a stereo DTS beside a 5.1 lossless track (a different mix), and DTS commentary are all kept.
- DTS that's the best track on the disc still gets its DD+ companion.
- DTS-HD High Resolution, AC-3 and other lossy tracks are unchanged.

#### Good to know

- Jobs already in the queue get the new audio plan when 0.10.7 starts. A file that's already finished keeps its tracks; use Tracks only to redo them.

#### Files

- `Upscale_0.10.7_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.10.7_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.10.7_aarch64.app.tar.gz`: used by the in-app updater.

## v0.10.6

**Widescreen upscales fit inside 4K.** A letterboxed source that's wider than 16:9 after its black bars are cropped, such as a 2.39:1 film or series, used to be scaled to 2160 tall and came out wider than 4K: 1920×804 became 5158×2160. It's now fitted to the 4K width, 3840×1608, the size a 4K Blu-ray uses.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### What changes

- **Upscales are never wider than 3840.** A picture wider than 16:9 is scaled to 3840 wide and keeps its shape, so it comes out shorter than 2160: 2.39:1 → 3840×1608, 1.85:1 → 3840×2076. 16:9 and narrower pictures (4:3, pillarboxed) are unchanged and still reach 2160 tall.
- **Plays on 4K TVs and streaming boxes.** 5158×2160 is past AV1 level 5.1, the most most TVs, Fire TV, Shield and Apple TV decode, so those files could refuse to play or be transcoded by the server. Fitted files are level 5.1.
- **Smaller and faster.** About a quarter fewer pixels to upscale and encode for a 2.39:1 source, with nothing lost on a 4K screen, which shows 3840 wide.
- The same rule applies to every upscale profile: Topaz, Real-CUGAN and ONNX models.

#### Good to know

- Files already made at 5158×2160 aren't changed. Encode them again to get the fitted size.
- A paused upscale of a source wider than 16:9 started on 0.10.5 starts over on 0.10.6, because its size changes. Other paused encodes resume where they stopped.

#### Files

- `Upscale_0.10.6_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.10.6_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.10.6_aarch64.app.tar.gz`: used by the in-app updater.

## v0.10.5

**HDR is kept at every size, 4K encodes lose their black bars, and every option explains itself.** An HDR source below 4K used to be upscaled and labelled SDR, so it played back washed out. It's now encoded with HandBrake at its own size with its HDR kept. HandBrake encodes crop black bars. Every option in the Add sheet, Rip sheet and Settings has a tooltip.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### What changes

- **HDR below 4K keeps its HDR.** A 1080p (or any sub-4K) HDR10, HDR10+, Dolby Vision or HLG source now goes through HandBrake at its own size, whichever profile you pick, the same way 4K sources do. Before, it went through the upscaler and came out labelled SDR BT.709 while its pixels were still HDR, so it looked washed out. The plan says why: `Route: encode only with HandBrake (1080p hevc HDR10, HDR kept at its own size instead of upscaling)`.
- **HandBrake encodes crop black bars.** 4K films, HDR sources and live action lose their letterbox or pillarbox bars, as the anime route already did. The bars are measured once per file at 9 points and the least aggressive crop wins, so a film that opens up to a taller frame in some scenes keeps its full picture. HDR10, HDR10+ and Dolby Vision metadata are unchanged, and VMAF compares against the same crop. Set `{"Crop": "off"}` in Advanced to keep the full frame.
- **Anime is now Anime (Real-CUGAN).** Same profile, clearer name: it upscales with the Real-CUGAN model through vs-mlrt. Queued jobs and settings files keep working.
- **A line under the profile buttons** says what the selected profile does, and that 4K and HDR sources are always encoded with HandBrake, never upscaled.
- **Tooltips on every option.** Rest the pointer on an option, or move to it with the keyboard, to see what it does, when to use it and what it costs. Options with one show a small ⓘ. Escape closes it.

#### Tested

- A 4K Dolby Vision + HDR10+ animated film, cropped from 3840×2160 to 3840×1608: HDR10, HDR10+ and Dolby Vision all present in the result.
- A 1080p HDR10 clip with the default Anime (Topaz) profile: encoded with HandBrake instead of upscaled, cropped to 1920×804, BT.2020 PQ with its mastering display and light levels kept, VMAF 98.7.

#### Good to know

- A resumable 4K or live-action encode started on 0.10.4 starts over on 0.10.5 when its file has black bars, because the crop changes the encode.
- An HDR source below 4K is no longer upscaled by any profile. Upscaling HDR properly needs HDR-aware models; for now its size and colour are kept.

#### Files

- `Upscale_0.10.5_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.10.5_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.10.5_aarch64.app.tar.gz`: used by the in-app updater.

## v0.10.4

**DD+ tracks made from 7.1 TrueHD now use the studio's own 5.1 mix.** A 7.1 TrueHD track, Atmos included, carries a 5.1 version mixed by the studio. Upscale now uses that version for the DD+ 5.1 companion instead of folding the 7.1 itself, which could clip when both pairs of surrounds were loud.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### What changes

- **7.1 TrueHD and TrueHD Atmos:** the DD+ 5.1 track is encoded from the 5.1 mix built into the TrueHD track. On a tested Atmos film it matched the old fold to within 0.2 dB, so it sounds the same, minus the risk of clipping in loud scenes.
- **7.1 DTS-HD MA:** unchanged. ffmpeg's DTS decoder has no built-in 5.1, so the rear surrounds are still folded into the side surrounds.
- **5.1 sources:** unchanged.

#### How good the DD+ 5.1 tracks are

We compared 960 kbps DD+ against DTS-HD MA, FLAC and TrueHD Atmos sources, channel by channel:

- Every channel stays in place, at the same level as the source (within 0.01 dB).
- Below 10 kHz, the difference from the source is about 40 dB below the signal; 960 kbps measures about 6 dB closer to the source than 640 kbps.
- Above about 19 kHz, the encoder rolls off a few dB.
- The DD+ track plays about 5 ms after the source track, far below what anyone can hear.

#### Good to know

- The original lossless track is still kept unless you choose to drop it. DD+ is the compatible version, not a lossless copy.
- DD+ 7.1 isn't possible with ffmpeg's encoder, which stops at 5.1.

#### Files

- `Upscale_0.10.4_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.10.4_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.10.4_aarch64.app.tar.gz`: used by the in-app updater.

## v0.10.3

**A dropped drive no longer fails the whole queue.** When the network share holding the sources went away overnight, the episode being encoded failed, and every job after it failed within seconds. The queue now waits for the drive and carries on once it's back. This release also includes 0.10.2's disk-space fixes, because 0.10.2 was never published: GitHub had no macOS build machine free.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### What changes

- **The queue waits for a drive that's out of reach.** Before each job, Upscale checks that the source and the output folder's drive can be reached. While one can't, nothing fails: the status line says `Can't reach Z:\. The queue carries on once it's back ...` and Upscale checks again every 15 seconds. Cancel, Stop after current, or removing the job ends the wait.
- **A job cut off by a dropped drive resumes.** It shows **Interrupted** instead of Failed, runs first once the drive is back, and keeps the chunks it already finished.
- **Clearer reason at startup.** If a drive is missing when Upscale opens, its jobs say `Couldn't reach Z:\, the drive this file is on. Retry once it's back.` instead of "moved or deleted".
- **macOS: free space on large network shares is read correctly** (from 0.10.2). The old reading wrapped around past 4 TB, so a share with 4 TB + 11 GB free showed as 11 GB and the batch stopped.
- **Smaller disk-space estimates** (from 0.10.2):
  - **4K encode-only jobs (HandBrake)** ask for room for 0.75 × the source, twice, instead of the whole source twice. Tracks only jobs still ask for the full size.
  - **The temp folder** needs only the temporary audio and the chunks.
  - **Temp and output folders on one drive** are checked together.

#### Good to know

- A file deleted from a drive that's still connected fails as before; the queue only waits on drives that are missing.
- If you unplug a USB drive on purpose while jobs for it are queued, the queue waits until you cancel or remove those jobs.
- Jobs that failed with "not enough disk space (batch stopped)" can be retried after updating.

#### Files

- `Upscale_0.10.3_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.10.3_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.10.3_aarch64.app.tar.gz`: used by the in-app updater.

## v0.10.2

**Batches no longer stop for "not enough disk space" when there's plenty.** On a Mac, a network share with more than 4 TB free could be read as almost full, and the free-space check before each job was stricter than it needed to be.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### What changes

- **macOS: free space on large network shares is read correctly.** The old reading wrapped around past 4 TB, so a share with 4 TB + 11 GB free showed as 11 GB and the batch stopped.
- **Smaller estimate for 4K encode-only jobs (HandBrake).** Finished files have come out at about half the source's size, so the check now asks for room for 0.75 × the source, twice (the video and the finished file exist together while muxing), instead of the whole source twice. Tracks only jobs, which copy the video, still ask for the full size.
- **The temp folder needs only what goes there.** That's the temporary audio, plus the chunks when an encode is chunked, instead of half the output estimate. A 4K encode-only job of an 88 GB film needed 83 GB free in the temp folder before; it now needs about 4 GB.
- **One check when the temp and output folders are on the same drive.** Both needs are added together, so neither check passes on its own while the drive can't hold both.

#### Good to know

- Jobs that failed with "not enough disk space (batch stopped)" can be retried after updating.

#### Files

- `Upscale_0.10.2_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.10.2_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.10.2_aarch64.app.tar.gz`: used by the in-app updater.

## v0.10.1

**Jobs whose files are gone no longer get stuck on Analysing.** If a queued file was deleted or moved while Upscale was closed, its job stayed on Analysing forever and couldn't be removed.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### What changes

- **Missing files fail with the reason.** At startup, a waiting job whose file is gone shows **Failed** with the message `Couldn't read … it was moved or deleted. Remove this job, or Retry once the file is back.` The same happens when a file disappears while its folder is being analysed.
- **Retry** on such a job fails it again while the file is still missing. Once the file is back, Retry analyses it as usual.
- **Analysing jobs can be removed** from the row, the right-click menu and the bar for several selected jobs. Only the running job can't be removed.

#### Good to know

- After updating, jobs that were already stuck turn **Failed** the first time Upscale starts, so they can be removed.

#### Files

- `Upscale_0.10.1_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.10.1_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.10.1_aarch64.app.tar.gz`: used by the in-app updater.

## v0.10.0

**Drop lossless audio once its DD+ track is made.** DTS, DTS-HD, FLAC and PCM tracks can now be dropped as soon as a DD+ track stands in for them, so files don't carry the same audio twice. Keeping them is still an option.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### Lossless audio

- **Settings → New jobs → Lossless audio** sets the default: **Keep** (the default after updating) or **Drop once the DD+ track is made**.
- **The Add sheet** shows the same choice under Original file, starting from the Settings default, so one folder or file can keep its lossless audio. Edit options keeps the choice.
- **The Rip sheet** has a matching checkbox, also starting from Settings.

#### What's dropped

- **DTS, DTS-HD, FLAC and PCM** tracks, but only once a DD+ track stands in for them in that language. That's either the DD+ made from them during the job or a DD+ already in the file, as with Tracks only on a file Upscale made before.
- **TrueHD and Atmos are always kept.** The DD+ made from them is plain 5.1, so dropping them would lose the Atmos channels.
- **A commentary track** without its own DD+ is kept.
- The plan and the episode log say why each track was dropped, for example `Audio #1 DTS [eng] -- drop (lossless; the DD+ track stands in for it)`.
- On the command line and in `upscale-settings.json`, the setting is `DropLossless`, for example `--set DropLossless=true`.

#### Cleaning up a library

Tracks only with Lossless audio set to Drop redoes a file's tracks without encoding the video:
- the DD+ track becomes the default audio,
- lossless copies are dropped,
- tracks are renamed, and
- the title is set from the file name.

#### Files

- `Upscale_0.10.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.10.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.10.0_aarch64.app.tar.gz`: used by the in-app updater.

#### Screenshot

This is a mock-up: the real interface, with an invented show.

**A season added with Tracks only, dropping lossless audio**

![The Add to queue sheet for D:\Shows\Harbor Street\Season 2 with the Live action profile, Tracks only ticked, Original file set to Keep and Lossless audio set to Drop once the DD+ track is made](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.10.0/lossless-audio.png)

## v0.9.1

**Every finished file is titled after its file name.** Before, Upscale kept the source's title, so a release name or the disc name from MakeMKV stayed on the file after an encode, and renaming the file didn't change it. Players and Jellyfin that show the title then showed the old one.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### What changes

- **The title matches the file name** in every mode: upscale, encode, HandBrake, Tracks only and test clips. `Harbor Street S01E03.mkv` is titled `Harbor Street S01E03`.
- **Renamed rips too.** Titles renamed in the Rip sheet are renamed before they're encoded, so they get the new name as their title.
- **Fixing older files:** add them with **Tracks only**. That redoes the audio and subtitles, fixes the title and copies the video as it is. Pick the profile the show's other files used.

#### Good to know

- **Rip only** files keep the disc's title until they're encoded or run through Tracks only.

#### Files

- `Upscale_0.9.1_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.9.1_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.9.1_aarch64.app.tar.gz`: used by the in-app updater.

## v0.9.0

**Tracks only: match the audio and subtitles without a video encode.** For files whose picture is already fine but whose tracks don't match the rest of the library, Upscale can now redo just the audio and subtitles and copy the video as it is.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### Tracks only

- Tick **Tracks only, no video encode** in the Add sheet (or Edit options for a waiting job).
- The audio and subtitles get the same treatment as an encode:
  - the same languages are kept,
  - DD+ is added where needed,
  - tracks are renamed,
  - the defaults are set, and the default audio goes first.
- **The video is copied bit for bit.** No upscale, no encode, no frame checks; the new file only has to pass its length check before the Original file choice (Keep, Delete or Replace) applies.
- **Pick the profile the other files used.** It still decides which audio and subtitles become the default. The video settings (CRF, preset, denoise, Topaz, film grain, resumable encoding, VMAF, test clip) are hidden, since they don't apply.
- The queue shows these jobs as **Tracks only**, and the plan says the video is copied as it is.

#### Also in every encode

- **The video track loses its old name and description.** Rips and downloads often carry a title or description text on the video track; the finished file no longer keeps it.
- **No second DD+.** A file that already has a DD+ (E-AC-3) track in a language gets no extra one in that language. When there's no DD+ yet and the source audio is DTS, FLAC or PCM, the new DD+ becomes the default.

#### Files

- `Upscale_0.9.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.9.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions. Use `--set TracksOnly=true`.
- `latest.json`, `Upscale_0.9.0_aarch64.app.tar.gz`: used by the in-app updater.

#### Screenshot

This is a mock-up: the real interface, with an invented show.

**A season added with Tracks only**

![The Add to queue sheet for D:\Shows\Harbor Street\Season 1 with the Live action profile and Tracks only ticked; the options show only Default audio, Default subtitles and Advanced](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.9.0/tracks-only.png)

## v0.8.0

**Rename each title before ripping.** Some discs store their episodes out of order, so the names the Rip sheet counts out can land on the wrong episodes. Each title can now take its own episode number or file name.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### Renaming titles in the Rip sheet

- **Rename** next to each ticked title's file name opens two fields:
  - **Episode:** type the right episode number. Only that title changes; the others keep their numbers. With TMDB episode titles in your library's names, the title follows the new number.
  - **File name:** type any name. It's saved in the same season (or movie) folder, `.mkv` is optional, and characters Windows can't use are cleaned up as usual.
- **A disc with episodes swapped**, say 1 and 2: set the first title to 2 and the second to 1.
- Renamed titles show **(changed)**, and **Reset** puts the counted name back.
- **No two titles share a name.** While a swap is half done, both titles turn red ("Another title has this name too"), and Rip stays off until it's fixed.
- Works with **Rip only** too: the raw rips are saved under the names you set.

#### Files

- `Upscale_0.8.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.8.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.8.0_aarch64.app.tar.gz`: used by the in-app updater.

#### Screenshot

This is a mock-up: the real interface, with an invented show and made-up numbers.

**The first two episodes swapped**

![The Rip sheet for a disc of Show Alpha: title 1 is renamed to episode 8 and title 2 to episode 7, both marked changed, with title 2's Episode and File name fields open and a Reset button](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.8.0/rename.png)

## v0.7.0

**A queue that's easier to manage, tidier audio and subtitle tracks, and Rip only.** Move whole selections in one go, send episodes to the top or bottom, and see where every file is. Finished files now put the default audio first and give subtitle tracks clear names. A disc can be ripped on one computer and encoded on another.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### Moving jobs around the queue

- **Drag a selection.** Select rows with Ctrl-click or Shift-click, then drag any of them by its handle (⠿): all the selected rows move together, in their queue order. A label next to the pointer shows how many jobs you're dragging.
- **The list scrolls while you drag.** Hold the pointer near the top or bottom edge of the list and it scrolls, faster closer to the edge. A job can go from row 150 to row 3 in one drag.
- **Move to top and Move to bottom** on every row, next to ↑ and ↓. With several rows selected, the selection bar has **Top**, ↑, ↓ and **Bottom**.
- **Right-click a row** for Move to top, Move up, Move down, Move to bottom, Edit options, Retry, Select all and Remove. On a selected row, the menu acts on the whole selection.
- **Keyboard:**
  - ↑ / ↓ pick the previous or next row, and Home / End jump to the first or last. Shift extends the selection.
  - Ctrl+A selects everything, and Esc clears the selection.
  - Alt+↑ / Alt+↓ move the selected rows one place, and Alt+Home / Alt+End move them to the top or bottom.
  - On a Mac, use ⌘ for Ctrl and Option for Alt; Home and End are Fn+← and Fn+→.
- **Moved rows stay in view**, so you can see where they landed.

#### Where each file is

- **The plan starts with the file's location.** `Source:` shows the full path, and `Saves to:` shows where the finished file goes, or "in place of the source" with Replace original.
- **The detail panel lists every place**, each with **Show in folder** and **Copy**:
  - A file: its source, its output (or where it will be saved, in grey until it exists), and its log.
  - A disc title: the disc and title number, the folder it's ripping into, the raw rip, and where the encode goes in the library.
  - Long paths are cut at the start, so the file name stays visible.
- **Show in folder works before the file exists**: it opens the folder the file will go into.

#### Rip only: encode on another computer

Tick **Rip only, encode on another computer** in the Rip sheet:

- **What it does:** each title rips as usual, and the raw rip is saved straight into its library folder under the name the sheet shows (`…/Season 1/Show S01E07.mkv`). Nothing is encoded on this computer.
- **On the computer that encodes:** add that season or movie folder with **Replace original**, and the encode replaces the raw rip in place. Computers sharing an output folder already avoid working on the same file.
- **Checks before ripping:** a rip doesn't start if a file with one of those names already exists, or if the library's drive lacks the space.
- **Saving to a network folder:** if the folder drops for a moment, Upscale retries for about 8 minutes. If it still can't save, the rip stays in the Rip folder and the row says where.
- **Afterwards:** a rip-only row ends as Done with its library path. **Re-run** encodes it on this computer instead, in place.

#### Audio and subtitle tracks

- **TrueHD Atmos stays the default audio.** TrueHD was meant to stay default over its DD+ copy, but the rule only recognised plain "TrueHD", so an Atmos track lost the default to the DD+ track. Both now stay default, wherever they sit in the language's tracks (the one with the most channels, leaving out commentary). Files encoded before 0.7 keep DD+ as their default.
- **The default audio comes first.** When the DD+ track is the default, it's now the first audio track in the file, followed by the original audio. Players that ignore the default flag start on the right track. A default original track (TrueHD) goes first the same way.
- **Subtitle tracks are named for their language and kind**, in every language you keep:

| The source's name has | New name |
|---|---|
| nothing special (or something meaningless) | **English Subtitles**, **French Subtitles** |
| SDH, "hearing impaired" or CC | **English SDH**, **Spanish SDH** |
| PGS | **English PGS**, **Spanish PGS** |
| forced (flag or name) | **English Forced** |
| commentary | **English Commentary** |
| signs and songs | **English Signs and Songs**, **Japanese Signs and Songs** |
| dubtitles | **English Dubtitles** |

- **Unchanged:** signs-and-songs tracks are still found by name, or by size under Auto, and are still the default subtitles for English audio.
- **New name for English signs tracks:** they used to be called just "Signs and Songs". Files encoded before 0.7 keep that name.
- **Tracks that would get the same name keep their original names.** For example, "Honorifics" and "No honorifics" stay distinguishable.
- **The plan shows each rename** as a `Rename S:` line.

#### Files

- `Upscale_0.7.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.7.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.7.0_aarch64.app.tar.gz`: used by the in-app updater.

#### Screenshots

These are mock-ups: the real interface, with invented shows, invented paths and made-up numbers.

**Three episodes selected, with the selection bar and the right-click menu**

![A queue of Lantern Street episodes with three selected: the selection bar shows Top, up, down and Bottom, and the right-click menu offers Move to top, Move up, Move down, Move to bottom, Edit options, Retry, Select all and Remove 3](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.7.0/menu.png)

**Where a ripping title's files are**

![The detail panel for a title being ripped: the disc and title, the folder it's ripping into, the raw rip, where the encode goes in the library and the log, each with Show in folder and Copy](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.7.0/locations.png)

**Rip only in the Rip sheet**

![The Rip sheet with four episodes ticked and Rip only, encode on another computer checked; the button reads Rip only 4 titles](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.7.0/riponly.png)

## v0.6.0

**Network folders that drop for a moment no longer fail a finished encode.** When a job saves to a NAS or another network folder, Upscale now builds the finished file on the local drive first, then copies it over and tries again if the connection drops.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### Why

Before, mkvmerge wrote the finished file straight into the output folder. If that folder was a network share and the connection dropped for a moment during those last few minutes, the job failed with `mkvmerge failed (exit 2)`, even after a day of upscaling. On Windows the episode log shows `Could not write to the destination file: 59`, which is Windows' "an unexpected network error occurred". The encoded video was kept, so a re-run recovered it, but only once someone noticed.

#### What changes

- **Built locally, then copied.** When a job's output folder isn't the folder that holds the encoded video, the finished file is built next to the video as `<name>.mux.mkv`. Upscale then copies it to the output folder and renames it.
- **Copies try again.** If the copy fails, Upscale waits 15 seconds, then 1, 2 and 5 minutes, starting the copy over each time. The job fails only if the folder stays unreachable for about 8 minutes. Every copy is flushed to the share and checked for the exact size. The episode log shows each retry, for example `Couldn't write to \\nas\media\… (…); trying again in 00:01:00`.
- **The final rename** from `.partial.mkv` to `.mkv` tries again the same way.
- **mkvmerge tries again** after 1 and 5 minutes if it fails. This helps when the main output folder is itself on a network share.
- **If it still fails,** nothing is lost: the encoded video and its chunks are kept, so **Re-run** only redoes the join, the audio and the mux. That takes minutes.
- **Cancel** works during the waits and partway through a copy, and deletes the local copy along with the other partial files.

#### Good to know

- **Local space while copying.** Jobs that save to another folder need room for one finished file next to the encoded video until the copy is done. This only lasts for the copy.
- **Slower failures.** A file that mkvmerge really can't put together now takes about 6 minutes longer to fail, because of the retries.
- **Finish chunked jobs before updating from 0.4 or older.** These versions use a different FFmpeg build from 0.5 and 0.6. Chunks only resume with the same encoder build, so a job that's halfway through starts over after the update. Updating from 0.5 doesn't have this problem.

#### Files

- `Upscale_0.6.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.6.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.6.0_aarch64.app.tar.gz`: used by the in-app updater.

## v0.5.0

**Tested tools, faster Anime AV1, and a quality score.** Every computer on the same Upscale version now runs the same tool versions. Anime AV1 jobs can encode several chunks at once. Encode-only jobs can measure their own quality with VMAF.

**Windows: ready.** **macOS (Apple Silicon): ready.**

#### Tools that change only with Upscale

**Each Upscale version installs exact, tested tool versions.** The tools folder used to take the newest release of Python, FFmpeg, MKVToolNix, HandBrakeCLI, 7-Zip and vs-mlrt, so a release made upstream could break a new install. Upscale 0.5.0 installs these, each checked against its SHA-256:

- FFmpeg 9.0.2 (BtbN build, with SVT-AV1)
- MKVToolNix 103.0
- HandBrakeCLI 1.11.2
- Python 3.12.16 with VapourSynth R79 and its plugins
- vs-mlrt v15.16
- 7-Zip 26.05

New tool versions arrive with Upscale updates. **Update tools** checks the tools against the versions this release expects and installs any that differ, then runs the self-tests. Tools that are already right aren't downloaded again.

**After updating, FFmpeg is downloaded once (about 190 MB).** Earlier versions installed BtbN's daily build, which BtbN deletes after a few weeks. Upscale now uses a month-end build, which BtbN keeps.

Not affected: MakeMKV stays current, since its trial and beta keys need that. Tools from **Use system tools** (winget or Homebrew) are also unchanged, and on macOS that's always the case.

#### Faster Anime AV1

**Encode several chunks at once.** Settings → Encoding → **Chunks at once (Anime AV1)** runs up to three encoders side by side on a resumable Anime AV1 job. On a CPU with many cores one encoder can leave cores idle, and two or three can finish sooner. How much sooner depends on the CPU, so compare the fps with **1** before you keep it. It starts at 1, so nothing changes until you choose more.

Upscaling profiles always encode one chunk at a time: the GPU is already busy with one. The queue row shows progress for the whole file. If one chunk fails, the others stop, and a retry continues from the chunks that finished.

#### Quality score

**Measure quality (VMAF).** Tick **Measure quality (VMAF, encode-only files)** in the Add sheet's Options, or put `"Vmaf": true` in a folder's `upscale-settings.json`. After the encode, Upscale compares the finished file with its source and shows the score on the row (**Done · VMAF 96.4**) and in the episode log. Above 95 is usually hard to tell from the source.

It works for files encoded without upscaling: Anime AV1, Live action and 4K sources. An upscale has no source of the same size to compare with, so upscaled files, inverse-telecined files and test clips are skipped, with the reason in the log. Every 5th frame is scored, and 4K sources use VMAF's 4K model. Measuring reads the whole file again, so it adds a few minutes per episode.

#### Fixes

- **Anime (vs-mlrt) on AMD and Intel graphics.** The tools folder asked vs-mlrt for a Vulkan package it doesn't publish, so the profile couldn't install on these cards. It now installs vs-mlrt's package for non-NVIDIA cards. This hasn't been tried with an AMD or Intel card yet.
- **Long queues** scroll and update more smoothly: rows off screen aren't drawn.

#### Files

- `Upscale_0.5.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.5.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions. They use the app's **Chunks at once** setting.
- `latest.json`, `Upscale_0.5.0_aarch64.app.tar.gz`: used by the in-app updater.

#### Screenshots

These are mock-ups: the real interface, with an invented show, invented paths and made-up numbers.

**A season of Anime AV1 jobs with their VMAF scores**

![Finished episodes showing Done with a VMAF score, and one encoding at 41.7 fps on chunk 4 of 7](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.5.0/queue.png)

**Measure quality in the Add sheet**

![The Add sheet with Anime AV1 picked and Measure quality (VMAF, encode-only files) ticked](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.5.0/add.png)

**Settings → Encoding**

![The Chunks at once (Anime AV1) setting, set to 2](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.5.0/settings.png)

**Update tools with tested versions**

![The Tools list with each tool's version, and the Update tools log installing the new FFmpeg build while the other tools are current](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.5.0/tools.png)

## v0.4.0

**Steadier long runs, and a queue that's easier to manage.** This release is mostly about what happens when things go wrong: a hung encoder, a power cut, a second copy of the app, two files with the same name. Each now ends with a clear message instead of a crash, a stuck job or a lost queue. The queue also gets multi-select, editing of queued jobs and whole-show folders.

**Windows: ready.** **macOS (Apple Silicon): ready.** Ejecting a disc after a rip is new on Windows and hasn't been tried with a real drive yet.

#### Queue

**Select several jobs.** Ctrl-click (⌘-click on a Mac) adds or removes a row, and Shift-click takes every row in between. With two or more selected, a bar above the queue offers **Edit options**, **Retry** and **Remove** for all of them.

**Edit a job's options after adding it.** Queued, failed, cancelled, interrupted and skipped jobs have **Edit options** in their detail panel. The sheet opens with the job's current options, including anything in Advanced, and **Save** analyses the file again with the new ones. A ripped disc title keeps its library folder and still deletes its raw rip.

**Retry failed and Remove failed.** When anything in the queue has failed or was cancelled, the toolbar has a button for each.

**Add a whole show.** **Add folder** (or dropping a folder) now brings the folders below it too, up to four levels: a show folder adds every season. Each folder is planned on its own, so a season's episodes still share one analysis. Hidden folders and your Output folder are left out.

#### When something goes wrong

**A job that hangs fails instead of waiting for ever.** If no new frame arrives for 15 minutes while the job isn't paused, it's stopped and fails with a reason in the queue. Before the first frame it waits 45 minutes, since the first run of a model can take a while to start. Retrying continues a resumable encode from its last finished chunk. HandBrake jobs get the same check.

**Two files with the same name.** Finished files are named after their sources, so `Episode 01.mkv` from two different shows would be written to the same file. Upscale now notices when a job is planned: the second one fails with a message naming the first, instead of being skipped as "output exists". Rename one of the files, or give it its own folder with `"OutputDir"` in Options → Advanced. Jobs that replace their original file aren't affected.

**A damaged queue or settings file is recovered.** Every save now keeps the one before it. If `queue.json` or `settings.json` can't be read when the app starts (after a power cut, for example), the previous save is restored and the status line says so. The unreadable file is kept next to it as `.json.bad`.

**Resumable encodes check their chunks.** A finished chunk is written to disk before it's marked done, and the mark records its size. When an encode resumes, each finished chunk is checked again, and one that was damaged is encoded again instead of failing the whole file at the end.

**One Upscale at a time.** Starting Upscale again brings the open window to the front. A second copy used to share the same queue and could encode the same file. Running `upscale-cli` alongside the app is also safe now: each skips files the other is working on, shown as "being encoded on *computer* by another Upscale process".

**Closing the window asks first** while a file is encoding or a disc is ripping.

**A job added while the queue runs gets the tools it needs.** Adding a Topaz job to a queue that started with encode-only jobs used to close the app. The tools are now set up before that job starts.

#### Faster

- **4K and Live action jobs start sooner.** The frame count comes from the file's own statistics when they match its length, instead of reading the whole file first, which can take minutes for a large film on a network drive.
- **Analysing a folder is faster.** Up to four files are read at the same time.
- **The window stays responsive** while a slow network drive answers, and the Log tab reads only the end of a long log.
- **Disc watching on Windows** only looks at disc drives, so it no longer wakes sleeping hard drives or touches network drives every few seconds.
- **Long queues** redraw only the running row as progress updates.

#### Fixes

- **Pause before HandBrake starts.** Pausing while a 4K job was still counting frames was ignored once HandBrake began. It now starts paused.
- **Tool downloads** continue where they stopped instead of starting over, and give up on a dead connection rather than waiting on it.
- **Two computers claiming the same episode** at the same moment could both start it. A claim is now complete before the other computer can see it.
- **Crashes leave a note** in `app.log`.
- **Windows: the disc is ejected** after its last title is ripped, as on macOS.

#### Files

- `Upscale_0.4.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.4.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.4.0_aarch64.app.tar.gz`: used by the in-app updater.

#### Screenshots

These are mock-ups: the real interface, with invented shows, invented paths and made-up numbers.

**Several jobs selected**

![Three queued episodes selected, with the bar for editing, retrying or removing them](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.4.0/select.png)

**Editing a queued job's options**

![The Edit options sheet, opened with the job's CRF, default audio and an Advanced setting already filled in](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.4.0/edit.png)

**Clear reasons when a job can't run**

![A same-name clash, a stalled upscale, a job that will resume at chunk 4, one skipped because another Upscale is on it, and the Retry failed and Remove failed buttons](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.4.0/failed.png)

**A damaged queue file, restored**

![The status line saying queue.json couldn't be read and the save before it was restored](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.4.0/restored.png)

## v0.3.0

**Rip your discs in Upscale.** Insert a Blu-ray or DVD and Upscale reads it, picks the titles worth ripping, suggests Jellyfin names, rips with MakeMKV and encodes each title as soon as it's ripped. The finished files go straight into your library folders.

**Windows: encoding ready, ripping not tested yet.** The ripping code includes Windows drive detection, but it has only been run with a real drive on macOS.

### Disc ripping

**The Rip sheet opens when a disc goes in.** Upscale checks every few seconds for a new Blu-ray (`BDMV`) or DVD (`VIDEO_TS`), then reads it with MakeMKV. The sheet stays available from the queue's **Rip disc** button until you eject the disc.

**It picks the titles for you.** Every title is listed with its length and size, and a short reason for the pick. You can change any of the ticks.

- **Movies:** a feature of an hour or more that's at least twice as long as anything else is the main title. When two cuts are nearly identical, the bigger is ticked and the other is listed as an alternate cut.
- **Shows:** titles of similar length are treated as episodes, and a title about twice as long is a double episode.
- **Skipped:** "play all" titles, duplicate playlists, extras and trailers stay unticked.

**Names that match your library.** Search TMDB from the sheet to fill in the name and year, or type the name yourself. New files follow the style already in the folder:

- **Movies:** flat `Name (Year).mkv` files, or a folder per movie, whichever the library folder mostly uses. A second ticked title becomes another version.
- **Shows:** an existing show keeps its folder, file prefix, season folders (custom arc folders too) and episode-title style. A new show gets `Name (Year)/Season 1/Name S01E01.mkv`, and double episodes are named `S01E07-E08`.
- **First episode:** suggested from what's already there. If the library ends at S01E06, the disc starts at S01E07.

**Choose languages for each disc.** Chips show the languages actually on the disc, with your default set already on. **Keep all** keeps everything, and `"KeepLanguages": "all"` does the same in settings files.

**Every title is a queue row from the start.** Rows go from Waiting to rip, to Ripping (GB done, MB/s and time left), to encoding, all on the same row. Titles rip one at a time, and each starts encoding while the next one rips. Removing a waiting title skips it, removing the ripping title stops just that one, and **Cancel rip** stops the rest. The disc ejects when its last title is ripped, and MakeMKV's messages are in the row's Log tab.

**The raw rip is deleted after a checked encode.** Rips can be 30 GB or more, so they're deleted for good rather than sent to the Trash, but only if the finished file's length matches the rip's. If it doesn't match, the rip is kept and the log says so.

### New settings

**Settings → Ripping** has everything for discs:

- **MakeMKV:** its status and a field for your key. The key goes straight to MakeMKV and Upscale doesn't keep it.
- **Library folders:** named categories such as Anime Shows or Movies, each a folder marked as Movies or Shows. On the Rip sheet, **Save to** lists them and also takes any other folder for a single rip.
- **Rip folder:** where raw rips wait to be encoded.
- **TMDB API Read Access Token:** free from themoviedb.org → Settings → API. Without it, you type names by hand.
- **Languages to keep:** what each disc starts with (default `eng, jpn, spa`).

### MakeMKV

Upscale doesn't include MakeMKV, because its licence doesn't allow that. It only installs it for people who rip.

- **macOS:** Homebrew has disabled its MakeMKV cask, so Upscale can install it for you after you approve once in Settings → Ripping → **Install MakeMKV**. It checks the download against MakeMKV's hash list, which must verify against MakeMKV's PGP key. Update tools then keeps it current.
- **Windows:** installed and updated with winget (`GuinpinSoft.MakeMKV`).
- **Registration:** ripping works while MakeMKV is registered or in its trial. Once neither holds, the Rip button is greyed out with a note on what to do. You can still open the sheet to check titles and names, and encoding isn't affected.

### Queue

- **Drag to reorder.** Each row has a handle: drag it and a blue line shows where the row will land. The ↑ and ↓ buttons are still there.
- **"Larger" when files grow.** The savings bar used to say "saved" even when the new files were bigger. It now says, for example, `47 MB larger` in amber.
- **"Encoding" on encode-only jobs.** Live action and Anime AV1 jobs no longer say "Upscaling + encoding".

### Fixes

- **Wrong frame rate on VC-1 Blu-ray rips.** The upscale routes could read a rip's frame rate as under half the real one (10.9 fps instead of 23.976). Every frame was there, so the frame check passed and the job said Done, but the video played at under half speed against correct audio. The rate from ffprobe now corrects this. Except with inverse telecine, a job also fails, keeping its video file, if the finished video's speed doesn't match the source. **If you've encoded VC-1 sources with an earlier version, check that they play in sync.**
- **Comparison images.** The log counted images that were never written, and now warns when some couldn't be made.
- **Frame counts on Dolby Vision files.** ffprobe's output for these files wasn't parsed, so the count became 0. The queue had no total, percentage or usable ETA, and the frame check after the encode was skipped without an error. Both now use the real count.

### Files

- `Upscale_0.3.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.3.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions. Ripping is only in the app for now.
- `latest.json`, `Upscale_0.3.0_aarch64.app.tar.gz`: used by the in-app updater.

### Screenshots

These are mock-ups: the real interface, with an invented show, invented paths and made-up numbers.

**A disc on the Rip sheet**

![The Rip sheet with titles picked, TMDB results and library names](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.3.0/rip.png)

**Ripping and encoding in the queue**

![The queue with finished, encoding, ripping and waiting rows](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.3.0/queue.png)

**Settings → Ripping**

![The Ripping settings: MakeMKV, library folders, rip folder, TMDB token and languages](https://raw.githubusercontent.com/rgbcoder001/Upscale/main/.github/release-notes/images/v0.3.0/settings.png)

## v0.2.0

**Windows: ready.** **macOS (Apple Silicon): ready.** macOS has now been tested on a real Mac: the test suite passes, the Topaz self-test passes on the Apple GPU, and Anime AV1 and Anime (Topaz) encodes pass their frame checks.

**Default for the original file.** Settings → New jobs → Original file sets what the Add sheet starts with: Keep, Delete or Replace with the new file. You no longer have to open Options for each folder you add.

**Original file is easier to reach.** The choice now sits right under the profile buttons in the Add sheet instead of inside Options.

**Update tools installs everything on macOS.** Missing tools are installed with Homebrew (`brew install`), and Update tools upgrades them (`brew upgrade`), the way winget does on Windows. If the VapourSynth venv (`~/upscale-venv`) is missing, the app creates it and installs VapourSynth into it. On a new Mac the only manual step is installing Homebrew and Topaz Video AI.

**Faster Topaz upscaling on Macs with less than 24 GB.** At 4K, Topaz and the AV1 encoder together need more memory than a 16 GB Mac has, so macOS was swapping to disk. On those Macs the app now limits both (Topaz `vram=0.5`, SVT-AV1 `lp=3`): measured 13% faster with 75% less swapping and no visible difference. Windows and Macs with 24 GB or more are unchanged, and your own `TopazFilter` or an `lp` in `SvtParams` always wins. The episode log says when the limits are used.

### Fixes

- **Screenshots after "Replace with the new file".** The comparison images were saved, but the Screenshots tab looked for them next to the finished file, which had moved back into the source's folder. It now finds them in the output folder's `compare` folder, including for jobs already in your queue.
- **Topaz on macOS.** Topaz's ffmpeg couldn't write its model cache inside the app bundle ("Operation not permitted"), so the Topaz self-test failed. Downloaded models and caches now go to `~/Library/Application Support/Topaz Labs LLC/Topaz Video AI/models`. Setting `TVAI_MODEL_DATA_DIR` yourself still overrides it.
- **Tools on macOS when the app is opened from Finder.** Apps started from Finder don't get your terminal's PATH, so the app couldn't see Homebrew's tools or the VapourSynth venv. It now adds `~/upscale-venv/bin` and Homebrew's `bin` folder itself.
- **Update tools on macOS** no longer downloads the Windows FFmpeg build (186 MB it couldn't use), and a missing HandBrakeCLI no longer stops the update.
- **No more `upscaled` folders next to your files.** `upscale-cli` used to put its logs (even for `plan`) in an `upscaled` folder beside the source. It now uses the app's Settings → Output folder unless you pass `--out`, so logs and comparison images from the app and the CLI are always in one place. Its temporary files use the app's Temp folder (or this computer's local work folder) instead of the output folder.
- **Moving the output folder.** If you move your logs and comparison images to a new Output folder, finished jobs in the queue find them there, so their Log and Screenshots tabs keep working.
- The Add sheet now waits for your saved settings before it opens, so it never starts from an out-of-date profile or original-file default.

### macOS setup

The Anime (Topaz), Anime AV1 and CG profiles; the Anime profile needs vs-mlrt, which has no macOS builds. Tools come from Homebrew:

- Install Homebrew from https://brew.sh (its installer asks for your password).
- Open Upscale → Settings → **Update tools**. It installs FFmpeg, SVT-AV1, MKVToolNix, HandBrakeCLI and Python 3.12 with Homebrew, and VapourSynth in `~/upscale-venv`.
- Install Topaz Video AI 7.x for macOS in `/Applications`, then open it once and sign in.
- The app is ad-hoc signed, not notarized. The first time, right-click the app → Open. If macOS says it is damaged, run `xattr -cr /Applications/Upscale.app`.
- Anime AV1 runs well on Apple Silicon. Topaz 4K upscaling works, but it's slower than on a PC with a fast NVIDIA GPU.

### Files

- `Upscale_0.2.0_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.2.0_aarch64.dmg`: macOS app (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.2.0_aarch64.app.tar.gz`: used by the in-app updater.

## v0.1.2

**Delete originals after encoding (optional).** The Add sheet has a new "Original file" choice. With "Delete", each source file is moved to the Recycle Bin (Trash on macOS) after its new file is finished and checked: every frame encoded, the mux succeeded, and the new file lasts as long as the source. Test clips never delete, and anything that doesn't check out keeps the original with a warning in the episode log. It's off by default. Network drives have no Recycle Bin, so there the original is deleted for good.

**Replace originals in place.** "Original file" in the Add sheet can also be "Replace with the new file": the new file moves into the original's folder under the original's name, and the original is deleted. Libraries like Plex or Jellyfin keep pointing at the same path.

The same options are `"DeleteSource": true` / `"ReplaceSource": true` in `upscale-settings.json`, or `--set DeleteSource=true` / `--set ReplaceSource=true` for `upscale-cli`.

### Also in this release

- The episode log's reason for the default audio language now labels 4- and 5-channel tracks as 4.0 and 5.0 (it said 3.1 and 4.1). Track names were already right.

### Files

- `Upscale_0.1.2_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.1.2_aarch64.dmg`: macOS app, experimental (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.1.2_aarch64.app.tar.gz`: used by the in-app updater.

## v0.1.1

**In-app updates.** From this version on, Upscale checks for a newer release when it starts and shows a banner when one is available. Settings → App updates also has a "Check for updates" button. Install and restart downloads the update, checks its signature, installs it and restarts the app. The queue and settings are kept, and installing is blocked while jobs are running.

**Install this version by hand once** (v0.1.0 has no updater). After that, updates arrive in the app.

**Windows: ready.** **macOS (Apple Silicon): experimental** — it builds and its tests pass in CI, but it hasn't been run on a real Mac yet. See the v0.1.0 notes for the Mac setup (Homebrew, Topaz Video AI 7.x, right-click → Open the first time).

### Also in this release

- When the queue runs out of work, it checks again the episodes another computer had claimed: one finished elsewhere shows as "encoded on …", and one whose claim was released or went stale is queued again here.
- Settings → Tools and Update tools use the Topaz folder and filter from your queued jobs' `upscale-settings.json`.
- Batch and plan logs older than 30 days are deleted; episode logs are kept. `app.log` is rotated at 5 MB.

### Files

- `Upscale_0.1.1_x64-setup.exe`: Windows installer (unsigned: SmartScreen may warn, More info → Run anyway).
- `Upscale_0.1.1_aarch64.dmg`: macOS app, experimental (ad-hoc signed: right-click → Open the first time).
- `upscale-cli.exe`, `upscale-cli-macos-arm64.tar.gz`: the command-line versions.
- `latest.json`, `Upscale_0.1.1_aarch64.app.tar.gz`: used by the in-app updater.

## v0.1.0

First release. Upscale batch-converts anime and CG to 4K AV1: drop in a folder, pick a profile, press Start.

**Windows: ready.** **macOS (Apple Silicon): experimental** — it builds and its tests pass in CI, but it hasn't been run on a real Mac yet.

### What it does

- **Profiles:** Anime (Topaz) (the default), Anime (vs-mlrt), Anime AV1 (encode only), CG, and Live action (HandBrake).
- **Chain:** VapourSynth prep (crop, IVTC, 10-bit) → Topaz Video AI 7.x `tvai_up` → SVT-AV1 (CRF 16, preset 5) → mkvmerge, with audio and subtitles renamed, defaults set and EAC3 companions added.
- **Resumable encoding:** about 4-minute chunks cut at scene changes; an interrupted episode resumes where it stopped.
- **Queue:** pause, stop after the current file, reorder, progress, ETA and projected size per file.
- **Two machines, one library:** with both pointed at the same output folder, claim files stop them encoding the same episode, and work folders stay on each machine's own disk.
- **Tools:** downloaded on first use into a private folder (Windows), checked against SHA-256.

### Windows

1. Install **Topaz Video AI 7.x** (7.1.5 tested; Topaz Video 1.1 and later removed the command-line ffmpeg this app needs). Open it once and sign in.
2. Run `Upscale_0.1.0_x64-setup.exe`. It installs for your user only, no admin needed. It's unsigned, so SmartScreen may warn: More info → Run anyway.
3. The first batch downloads its tools: about 400 MB, about 1 GB once unpacked. vs-mlrt adds about 5 GB, and only the Anime (vs-mlrt) profile needs it.

`upscale-cli.exe` is the same engine on the command line (`upscale-cli --help`).

### macOS (experimental)

Only the Anime (Topaz), Anime AV1 and CG profiles; vs-mlrt has no macOS builds. Tools come from Homebrew:

```sh
brew install ffmpeg svt-av1 mkvtoolnix handbrake
python3.12 -m venv ~/upscale-venv && source ~/upscale-venv/bin/activate
pip install vapoursynth==79 "vapoursynth-bestsource<22" vapoursynth-vivtc vapoursynth-descale vapoursynth-mvtools vapoursynth-akarin
```

- Install Topaz Video AI 7.x for macOS in `/Applications`, then open it once and sign in.
- `Upscale_0.1.0_aarch64.dmg` is ad-hoc signed, not notarized. The first time, right-click the app → Open. If macOS says it is damaged, run `xattr -cr /Applications/Upscale.app`.
- `upscale-cli-macos-arm64.tar.gz`: the CLI. Start it from a terminal where the venv is active, so it finds VapourSynth.
- Not tested yet: the Topaz self-test on Apple GPUs (`device=0`), real encodes, and speed.

### Known limits

- Installers are unsigned, and there are no automatic updates. To update, install the new version over the old one; the queue and settings are kept.
- Live-action upscaling and an H.265 output aren't built yet.
