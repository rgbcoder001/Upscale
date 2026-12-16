# Choosing an upscaler for SD animation: tests behind Upscale 0.13

*December 2026. This study is the basis for the 0.13.0 defaults: the Real-ESRGAN + waifu2x route, the Topaz Iris option, 1080p output for small sources, and the per-show `AutoPick`.*

*Show names in this paper and its charts are made up. Each stands for one real show, and the same name means the same show throughout.*

## Abstract

We compared seven AI upscalers and two pre-processing steps on 480p and 576p animation: anime DVDs, Western cartoon DVDs, VHS and tape masters, web rips and fan encodes. The comparisons covered 26 shows. No single upscaler won everywhere.

- **Clean SD:** Real-ESRGAN AnimeVideo v3 mixed 70/30 with waifu2x CUNet was best on DVD-grade sources. It keeps the original line weight and colour and some of the grain.
- **Poor SD:** Topaz Iris was best on low-bitrate, tape and very small sources. On those, Real-ESRGAN turns blur and blocking into heavy dark outlines.
- **Real-CUGAN:** the previous default for anime. It redrew every source tested, adding outlines and flattening painted backgrounds.
- **Output size:** on a 4K screen, 1080p and 2160p output of SD and 720p sources looked the same. 2160p took about 3.5–4 times as long and 2.3–2.5 times the space.

Upscale 0.13 now picks the upscaler once per show from two sampled episodes. It uses three source measures:

- bits per pixel, from ffprobe;
- picture size;
- a new colour-detail measure that finds tape masters.

Auto's pick looked best, or acceptable, on 24 of the 26 shows compared by eye. The two misses are a soft DVD (*Iron Brawler*) and a 720p VHS transfer, which keeps the profile's Proteus although Iris looked better. We also tested a measure that catches it: comparing the two upscalers' outputs directly. We rejected it because it's unreliable near its cut-off and slow, as Figure 3 shows.

*Follow-up (15 December 2026, section 5.5):* the study judged faithfulness. Judged on a clean look instead, the library's owner prefers Topaz Proteus on clean DVDs. A new `CleanSdUpscaler` setting chooses what clean SD gets, and this owner's copy uses Proteus. The built-in default stays Real-ESRGAN + waifu2x.

## 1. The question

Upscale's Anime (Topaz) profile used Topaz Proteus for everything, and the Anime profile used Real-CUGAN. A large part of a typical cartoon and anime library is 480p DVD material, and that material varies:

- grainy film-era DVDs;
- clean digital-era DVDs;
- tape-mastered shows;
- low-bitrate fan encodes;
- web rips.

We set out to answer three questions:

1. Which upscaler gives the most faithful result on each kind of SD source?
2. Should SD and 720p go to 2160p or 1080p?
3. Can the app tell those kinds of source apart by itself, so nobody has to choose?

## 2. Method

**Sources.**
- **Selection:** we scanned a real library of about 1,100 show and movie folders and took one episode from each. From that scan we picked shows covering every kind of source above. All were judged at SD (576 lines or fewer), apart from two 720p and one 1080p source used for the output-size question.
- **Segments:** for each show we cut a 45-second lossless segment from the middle of an episode. The segment kept the source's colour matrix, aspect ratio, crop and inverse telecine, exactly as the app would plan them.

**Upscalers.**
- Real-CUGAN (pro models: conservative, no-denoise and denoise-3), Real-ESRGAN AnimeVideo v3, waifu2x CUNet and mixes of the last two. These run through VapourSynth and vs-mlrt with TensorRT.
- Topaz Video AI: Proteus 4 (manual settings and auto), Iris 3 and Artemis (HQ and MQ).
- A DPIR denoise and deblock pass before the AI model.

**Judging.**
- **Frames:** three frames per segment (four for the first Thunder Saga Z tests, ten for the drift check in section 5.4), upscaled to the same output size.
- **Viewing:** crops of line art, painted backgrounds and grain, shown at 100% on a 4K canvas next to a plain resize of the source.
- **Order:** we chose the better upscaler for each show by eye before computing any measure, and wrote the verdicts down first. That way a number couldn't sway a verdict.

**Encodes.**
- The routes that passed were then run through the app's own command-line planner and encoder on 720-frame clips. For one full Thunder Saga Z episode, we encoded the whole thing.
- This checks speed, size, colour tags, audio and subtitles end to end.

## 3. Results by upscaler

| Upscaler | Line art | Backgrounds and grain | Verdict |
|---|---|---|---|
| Real-CUGAN (all three modes) | Thick, hard, turned black (brown cel lines lose their colour) | Grain wiped; painted backgrounds posterized, with invented outlines | ❌ Redraws the show |
| DPIR, then Real-CUGAN or Real-ESRGAN | Same as without | Deblocking over-saturated colour | ❌ No help |
| Real-ESRGAN AnimeVideo v3 | Clean, original weight and colour | Grain removed; painting kept but slightly smooth | ✅ Good on clean SD |
| waifu2x CUNet (noise 0) | Barely changed | Grain kept | ➖ Too gentle alone |
| **Real-ESRGAN 70% + waifu2x 30%** | Clean, faithful | Paint texture and a little grain kept | ✅✅ Best on clean SD |
| Topaz Proteus 4 | Faithful but soft; added outlines inside highlights on some shows | Light grain kept | ✅ on DVDs, never the best at SD |
| **Topaz Iris 3** | Cleanest on poor sources; line colour kept | Removes noise, dot crawl and blocking | ✅✅ Best on poor SD |
| Topaz Artemis HQ / MQ | Slightly wobbly lines | MQ keeps the most texture | ➖ |

**Why Real-ESRGAN fails on poor sources.** Real-ESRGAN treats what it sees as detail. On a blurred or blocky source, it reads the soft halo around a line as part of the line and makes it darker and thicker. It also sharpens compression edges into halos and keeps the dot crawl of tape sources. Iris is trained for degraded video: it removes those defects first, then rebuilds the line.

**Why the waifu2x mix.** On its own, Real-ESRGAN makes painted backgrounds look slightly plastic. Mixing in 30% of a gentle waifu2x upscale brings back the paint texture and a hint of grain without softening lines. We judged 30% best of the mixes tried.

**Why not Real-CUGAN.** Real-CUGAN repainted every source we tested: DVDs, VHS and web rips. It turned a VHS movie (*Arena Legends: The Movie*) into flat vector art. Denoise level made little difference.

## 4. Output size: 1080p, not 2160p, for sources of 720p and below

![Figure 4](img/fig4-1080p-vs-2160p.svg)

On a 4K canvas viewed at 100%, the 1080p output of a 480p DVD was indistinguishable from the 2160p output, with Real-ESRGAN and with Topaz alike. A 480p source has no more detail to give, and the 4K TV's own scaling from 1080p is as good as the model's last 2× step.

We repeated the test on a true-detail 720p source (a 1080p episode scaled down to 720p) and on a 720p VHS transfer. The result was the same.

At 2160p the AV1 encoder, not the AI model, is the bottleneck. Our measurements:
- **480p DVD episode (Figure 4):** about 3.5–4× the encode time and 2.5× the size at 2160p.
- **720p VHS transfer:** 2.5× the time and 2.3× the size.
- **Whole 291-episode series:** about 11 days of encoding at 1080p, against about 40 days at 2160p.

So `Height` now defaults to 1080 for sources of 720 lines or fewer. Setting it explicitly still applies to any source.

## 5. Choosing the upscaler per show

Testing showed that the right upscaler depends on the source, not the genre. So `AutoPick` judges each show (a season folder, or a single file) once, from two episodes a third and two thirds of the way in. All episodes of the show then use the same upscaler, so a season doesn't change look halfway through.

### 5.1 Bitrate

![Figure 1](img/fig1-bits-per-pixel.svg)

Bits per pixel is bitrate ÷ (width × height × frame rate). Codecs differ in efficiency, so we normalise to H.264 terms: AV1 ×2, HEVC and VP9 ×1.5, H.264 and VC-1 ×1, others (MPEG-2, MPEG-4 ASP) ×0.8.

Untouched DVD rips sit around 0.35–2.3. Poor sources sit mostly below 0.27.

The overlap below 0.27 can't be resolved by bitrate. Efficient fan encodes (*Pirate Recut*, *Sewer Squad 2003*) sit at the same bitrate as poor sources (*Sewer Squad 1987*, the *Ninja* AMV). Real-ESRGAN was better on the first pair and clearly worse on the second.

**The two mistakes aren't equal.**
- Iris on a good source is only slightly less crisp.
- Real-ESRGAN on a poor source looks bad: heavy outlines and halos.

So below 0.27 Auto uses Iris. All four good shows below the line still looked good with Iris. We judged them acceptable, not misses.

Two rules come with the bitrate check:
- **Small pictures** (under 400 lines *and* under 700 wide) are always poor. The width test keeps cropped widescreen DVDs, such as a 712×358 picture, from counting as small.
- **Above SD** (over 576 lines), bitrate doesn't separate good from poor: good 720p encodes use 0.05–0.16 bits per pixel. Those shows keep the profile's own upscaler.

### 5.2 Tape masters

![Figure 2](img/fig2-tape-colour-detail.svg)

*Arena Legends* was mastered on tape but released at DVD bitrate. Nothing ffprobe reports gives it away, and Real-ESRGAN kept its dot crawl and colour bleed.

Tape's composite colour carrier leaves busy, smeared edges in the colour planes. A clean digital master has colour edges far weaker than its brightness edges. So for an SD show that passes the bitrate test, `analyze.py --tape` measures the colour detail:

- **Measure:** the mean Sobel edge strength of the U plane divided by that of the luma plane, as a median over 15 frames.
- **Result:** the tape master measured 0.58–0.75 across four episodes. Every other source measured 0.17–0.44. That also held for other shows from the library scan that weren't compared by eye.
- **Cut-off:** 0.52, in the gap.
- **Cost:** about 2–5 seconds per sampled episode.

We also tried an edge-width measure, which separated the tape master just as well. We dropped it because film grain inflated it: *Thunder Saga Z* and *Thunder Saga* (1986) measured as wide as tape.

### 5.3 Measures that didn't work

We tested these on the source alone, and none of them separated the soft sources (*Iron Brawler*, *Sewer Squad 1987*) from good ones:

- **Sharpness:** high-frequency energy.
- **Noise:** the estimate the app's analysis already makes.
- **Ringing and edge width.**
- **Colour detail:** Iron Brawler's 0.20 sits among the clean DVDs in Figure 2.

### 5.4 Comparing the outputs directly (rejected)

![Figure 3](img/fig3-drift-rejected.svg)

The last idea was to stop measuring the source and measure what each upscaler does to it:

1. Upscale sample frames with both upscalers.
2. Scale both results back to the source size.
3. Compare how far each has drifted from the source at the line art.

On a soft source, Real-ESRGAN invents heavy outlines, so it drifts much more than Iris.

**First test.** On three frames per show this looked promising. A cut-off of 1.3 sorted all 19 earlier shows correctly. It also kept seven fresh shows on Real-ESRGAN, all of which Real-ESRGAN won by eye.

**Ten frames.** With ten frames per show near the cut-off, the medians still split, but only by about 0.1, while single frames ranged by ±0.4. At realistic sample sizes:
- clean shows near the line (*Thunder Saga Z*, *Pirate Recut*, *Data Wanderer*) would sometimes get Iris;
- borderline poor shows (*Stone Guardians*) would sometimes still get Real-ESRGAN.

**Cost.** The check would also add 2–3 minutes of rendering to every plan, and it needs both upscalers installed at planning time.

We didn't build it.

### 5.5 Clean SD: Proteus as a choice (follow-up, 15 December 2026)

**Why.** Sections 3 and 6 rank upscalers by faithfulness: line weight, line colour and grain as in the source. On *Rune Knights* (a clean, telecined DVD at 0.45 bits per pixel), the library's owner compared Real-ESRGAN + 30% and + 50% waifu2x, Proteus and Iris on the same 30-second clip. They preferred Proteus, which kept the painted backgrounds best; Iris was close but softer and slower. Their criterion is a clean, natural-looking picture, not the most faithful one, and they expected the same on clean DVDs in general.

**Test.** Four more clean DVD shows from the library, all of which `AutoPick` sends to Real-ESRGAN: a 2002 MPEG-2 DVD with painted backgrounds (0.45 bits per pixel), a 1999–2000 cel-era show with grain (H.264, 0.45), a 2002 digital-era show (HEVC, 0.30) and a 2001 cel-shaded action show (H.264, 0.39). Each got a 720-frame `upscale-cli run --test-clip` with the default and with `--set Upscaler=topaz --set AutoPick=false --set TopazModel=proteus`. The app's own comparison frames (four per clip) were set side by side as source, Real-ESRGAN + waifu2x and Proteus, and viewed at 100% and 200%.

| | Real-ESRGAN + 30% waifu2x | Topaz Proteus 4 |
|---|---|---|
| Line art | Crisp; darker and thicker than the source on all four | Softer; weight and colour close to the source |
| Backgrounds and grain | Grain removed, flat fills | Paint texture and light grain kept |
| Outlines inside highlights | None | Mild on two of four: a dark, slightly green edge along light lines on a face, and thin bright rims inside hair shine. Seen at 200%, hard to see at 100%. None on the other two |
| Speed (RTX 5090, 720 frames) | About 35–40 s | About 35–40 s |

**Verdict.** The owner chose Proteus for clean SD. The study's ranking stands for its criterion: by faithfulness, Real-ESRGAN + waifu2x is still sharper and has no highlight outlines. Proteus is the better match for a preference for a clean look that stays near the source's line weight.

**What changed.** `CleanSdUpscaler` (`esrgan` or `proteus`) picks what `AutoPick` gives clean SD. It is in Settings → Encoding (the app's `cleanSdUpscaler`, which also applies to `upscale-cli`), and can be set in `upscale-settings.json` or with `--set`. Low-quality, tape and above-SD shows are picked for as before. A show already picked keeps its upscaler. The built-in default stays `esrgan`. This owner's settings use `proteus`.

## 6. The rules in 0.13

```mermaid
flowchart TD
    A[Show: two sampled episodes] --> B{Upscaler, model or filter set by hand?}
    B -- yes --> Z[Use the user's choice]
    B -- no --> C{Over 576 lines?}
    C -- yes --> P[Profile's upscaler: Topaz Proteus]
    C -- no --> D{"Small picture, or under 0.27 bits per pixel?"}
    D -- yes --> I[Topaz Iris]
    D -- no --> T{"Colour detail over 0.52 (tape master)?"}
    T -- yes --> I
    T -- no --> S{"CleanSdUpscaler = proteus?"}
    S -- yes --> PR[Topaz Proteus]
    S -- no --> W{Windows with vs-mlrt?}
    W -- yes --> E["Real-ESRGAN + 30% waifu2x"]
    W -- no --> P
```

- **When it runs:** only for the Anime (Topaz) profile, when nothing that sets the upscaler is chosen by hand. It's stored with the queued jobs, so every episode and every replan agrees, and it isn't measured again after a restart.
- **The plan says why**, e.g. `Picked: Topaz Iris [tape-sourced picture (colour detail 0.66, dot crawl or colour bleed)]`.
- **Ties** between the two sampled episodes go to Iris.

**Accuracy on the 26 shows compared by eye:**

| Outcome | Shows |
|---|---|
| Best upscaler picked | 20 |
| Iris picked where Real-ESRGAN was slightly better, Iris still good | 4 (*Shrine Keeper*, *Pocket Critters*, *Pirate Recut*, *Sewer Squad 2003*) |
| Worse upscaler picked | 2 (*Iron Brawler*: soft DVD, gets Real-ESRGAN; *Arena Legends: The Movie*: 720p VHS, gets Proteus where Iris was better) |

For shows like these, choose **Topaz Iris** in the Add sheet's Upscaler menu.

## 7. Bugs found while testing (fixed in 0.13)

- **Double upscale pass.** `upscale.vpy` ran model passes until the frame reached the target height. A 4× model on 480p gives 1920 lines, which is short of 2160, so it ran a second 4× pass to 7680 lines and threw most of it away. Passes now stop within 15% of the target. This saved about 25% of 2160p encode time with 4× models.
- **10-bit telecined sources** failed inverse telecine ("needs an 8-bit source"). Fields are now matched on an 8-bit copy, and frames are taken from the full-depth clip.
- **Crops not a multiple of 4** (e.g. 708×470) crashed Real-CUGAN's TensorRT engine and waifu2x. The picture is now mirror-padded for the model and cropped back.
- **Audio track names** lost which dub was which: two English stereo tracks from different years both became `English - FLAC 2.0`. With `KeepAudioTitles`, the source's own title is kept in the name.

## 8. Limitations and future work

- **Small sample.** Each show was judged on three frames from one segment, by one viewer, on one display. The comparisons were careful but not blind.
- **Calibration.** The bitrate and colour-detail cut-offs come from the 26 shows compared by eye plus other shows measured in the library scan. Shows unlike any of these, such as heavily filtered fan restorations, may land on the wrong side.
- **macOS.** vs-mlrt isn't available there, so clean SD on macOS keeps Topaz Proteus.
- **Above SD**, bitrate can't tell good from poor, so 720p and up always get the profile's upscaler. A 720p VHS transfer would be better with Iris; its colour detail (0.38) doesn't mark it as tape.
- **Soft DVDs** remain the known gap at SD. A cheaper sign of softness that holds across more examples would close it. Candidates are a measure of line-edge profile, or a small learned classifier trained on frames labelled by eye.

## Appendix: reproducing the measures

- **Bits per pixel:** `core/src/pick.rs` (`bits_per_pixel`, `codec_factor`).
- **Colour detail:**
  ```
  python resources/scripts/analyze.py --src <file> --tape
  ```
  It prints `{"tape": {"chroma": …, "tape": …}}`.
- **A plan, with the pick and its reason:**
  ```
  upscale-cli plan <show folder or file>
  ```
