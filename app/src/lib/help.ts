// Every option's explanation, shown as a tooltip (see Tip.tsx) and, for the profiles, as the
// line under the buttons. Kept in one place so the wording stays consistent with the engine
// (core/src/plan.rs decides the routes these describe).

import type { ProfileId } from "./api";

/** True for every profile: shown with the profile description and in the profile tooltips. */
const HANDBRAKE_RULE =
  "4K sources are never upscaled: they're encoded with HandBrake at their own size, with HDR10, HDR10+ and Dolby Vision kept and black bars cropped. Smaller HDR sources are upscaled with Topaz and stay HDR, with HDR10+ and Dolby Vision 7 and 8 kept (not on macOS); other smaller HDR is encoded at its own size.";

/** One line under the profile buttons. */
export const PROFILE_SUMMARY: Record<ProfileId, string> = {
  "anime-topaz": "Upscales anime and cartoons with Topaz Video AI (Proteus), then encodes to AV1.",
  anime: "Upscales anime to 4K with Real-CUGAN or Real-ESRGAN (vs-mlrt), anime-trained models, then encodes to AV1.",
  "anime-av1": "Keeps anime at its own size: crops black bars, undoes telecine and encodes to AV1. No AI upscaling.",
  cg: "Upscales CG and 3D animation to 4K with Topaz Video AI, then encodes to AV1. English audio by default.",
  live: "Encodes live action with HandBrake at its own size (AV1, CRF 14, SSIM tune). No upscaling.",
};

/** The profile buttons' tooltips: the summary, what it needs, and the 4K/HDR rule. */
export const PROFILE_HELP: Record<ProfileId, string> = {
  "anime-topaz": `${PROFILE_SUMMARY["anime-topaz"]} The default. Needs Topaz Video AI installed. ${HANDBRAKE_RULE}`,
  anime: `${PROFILE_SUMMARY.anime} It can also find the show's true drawn resolution first. Windows only; fastest on an NVIDIA GPU. ${HANDBRAKE_RULE}`,
  "anime-av1": `${PROFILE_SUMMARY["anime-av1"]} Much faster and smaller than an upscale, and the only anime profile that can run several chunks at once and measure VMAF. ${HANDBRAKE_RULE}`,
  cg: `${PROFILE_SUMMARY.cg} English audio and no default subtitles. ${HANDBRAKE_RULE}`,
  live: `${PROFILE_SUMMARY.live} Black bars are cropped and HDR10, HDR10+ and Dolby Vision are kept. English audio, no default subtitles.`,
};

export const PROFILE_NOTE = HANDBRAKE_RULE;

/** The Add sheet (and Edit options). */
export const ADD_HELP = {
  tracksOnly:
    "Leaves the video exactly as it is and only redoes the audio and subtitles: keeps your languages, adds DD+ 5.1 where needed, renames tracks and sets the defaults. Takes minutes, not hours.",
  rebuildDdPlus:
    "Makes the DD+ track again from the lossless track in its language (TrueHD, DTS-HD MA, FLAC or PCM) and drops the old one, so files from older versions get the current DD+ encode. Kept as they are: DD+ with Dolby Atmos, DD+ with no lossless track to rebuild from, and commentary.",
  original:
    "What happens to the source once the new file passes its checks. Keep leaves both; Delete sends the source to the Recycle Bin; Replace puts the new file in its place under the same name. Network drives have no Recycle Bin, so deleting there is permanent.",
  lossless:
    "DTS, DTS-HD MA, FLAC and PCM tracks can be dropped once their DD+ 5.1 copy exists, to save space. TrueHD and Atmos are always kept. Keep if you play lossless audio through a receiver.",
  crf:
    "Quality target for the AV1 encode: lower is better quality and bigger files. Each step of 1 changes the size by roughly 10%. Blank uses the profile's default.",
  target:
    "Instead of a CRF, a VMAF score (70 to 99) to reach against the upscaled picture. Upscale tries a few CRFs on samples, some minutes once per show, and uses the highest that reaches it for every episode. CRF 16 scores about 97; 95 is about half the size, and softer. HDR and HandBrake files keep the CRF.",
  preset:
    "Encoder speed from 0 (slowest, smallest) to 13 (fastest). 5 is a good balance; 4 saves a little space for a lot more time, 6–8 are much faster. Blank uses 5.",
  model:
    "The AI model for the Anime profile. Real-CUGAN cleans hard: on grainy DVDs it can flatten painted backgrounds, draw dark outlines around them and darken line art. Real-ESRGAN keeps lines and colours as drawn. Real-ESRGAN + waifu2x also keeps some grain and texture: the best match for grainy SD and DVD anime.",
  height:
    "How tall the upscaled picture is. Auto makes 1080p from SD and 720p sources and 4K from the rest: from SD and 720p, a 4K upscale looks the same on a 4K TV as 1080p but takes over twice the time and space.",
  keepAudioTitles:
    "Adds the source's own track title to each audio name, e.g. English - DD+ 2.0 - 1999 Original FUNi Dub, so several dubs or mixes in one language stay tellable apart. Format and channel words the title repeats are left out.",
  denoise:
    "Real-CUGAN's noise removal before upscaling. Auto measures each file's noise and picks a level. Light keeps more texture; Strong cleans noisy DVDs but can smooth fine lines.",
  native:
    "Many anime are drawn below 1080p and scaled up for Blu-ray. Auto finds that true resolution and works from it, which gives sharper lines. Off upscales the 1080p picture as it is.",
  topaz:
    "The Topaz upscaling filter, as tvai_up settings. Blank uses Proteus with Upscale's tested settings. Only change it if you know Topaz's filter options.",
  proteusPreset:
    "Settings you saved, or Upscale's own. A preset named like a show is picked by itself when you add that show.",
  proteusCompare:
    "Upscales one frame, or a second and a half of movement, with up to three settings, so you can pick by eye before committing hours. The queue must be stopped.",
  proteusEstimate:
    "On: Topaz measures the picture and the sliders push its result up or down. Off: the sliders are the exact strengths, the same for every scene.",
  defaultAudio:
    "Which audio track players pick first, as a language code (eng, jpn, …). Blank uses the profile's rule: anime picks English when it has more channels, else Japanese.",
  defaultSubtitles:
    "Which subtitles players show by default: a language code, or none. Blank uses the profile's rule: full subtitles with Japanese audio, signs and songs only with English.",
  filmGrain:
    "Measures the source's grain and has the player re-create it, so the encoder spends far fewer bits on grain. Saves a lot of space on grainy film and older anime. Turn it off if you see grain added to clean digital animation.",
  resumable:
    "Encodes in pieces: about 4 minutes for upscales, 10 for films encoded at their own size. Closing the app, a crash or a restart only loses the piece in progress. Leave it on unless you're comparing encodes.",
  vmaf:
    "After the encode, scores how close the new file is to its source (VMAF, 0–100; 95+ is visually the same). Only for files encoded at their own size: Anime AV1, Live action, 4K and HDR. Reads the whole file again, adding a few minutes.",
  testClip:
    "Encodes 30 seconds from the middle of each file, video only, to check the look and the speed before committing hours. The source is never deleted or replaced.",
  advanced:
    'Any engine setting as JSON, for options without a control here, e.g. {"Temporal": true} or {"Height": 1080}. Settings here win over the fields above.',
} as const;

/** The Rip sheet. */
export const RIP_HELP = {
  title:
    "Tick each title to rip. Upscale pre-ticks the main feature or the episodes and leaves out extras, duplicates and short clips.",
  rename: "Change this title's episode number or file name, e.g. when a disc has its episodes out of order.",
  episode: "The episode number this title gets. The titles after it keep counting from the first episode.",
  fileName: "A file name of your own for this title, without the extension. Blank uses the Jellyfin-style name shown.",
  search:
    "Searches The Movie Database to fill in the name, year and episode titles. Needs a TMDB token in Settings → Ripping.",
  name: "The movie or show name used for the folder and file names in your library.",
  year: "The release year, added to the folder name so Jellyfin matches the right movie or show.",
  type: "Movie saves one file in its own folder. Show saves episodes in the show's Season folder, named SxxEyy.",
  saveTo: "The library the files go to, from Settings → Ripping, or any folder you choose for this rip.",
  season: "The season number for these episodes. Upscale suggests the next one from what's already in the library.",
  firstEpisode: "The episode number of the first ticked title. Suggested from the last episode already in the library.",
  keepAll: "Keeps every audio and subtitle language on the disc, ignoring the choices beside it.",
  language: "Keeps this language's audio and subtitles. Untick it to leave that language out of the finished file.",
  dropLossless: ADD_HELP.lossless,
  ripOnly:
    "Rips and saves the raw titles to the library without encoding them here, for encoding on a faster computer. On that computer, add the folder with Replace original.",
} as const;

/** Settings. */
export const SETTINGS_HELP = {
  outputDir:
    "Where finished files go when they aren't replacing their source, plus logs, the analysis cache and comparison images. One folder for every profile.",
  toolsDir:
    "Where Upscale downloads its own copies of FFmpeg, Python with VapourSynth, vs-mlrt, MKVToolNix and HandBrakeCLI (about 4–5 GB). Each download is checked before use.",
  tempDir:
    "Working space for resumable encodes and temporary audio; a 4K film can need tens of GB. Blank uses this computer's local app data, never a shared drive.",
  systemTools:
    "Uses tools from your PATH, your package manager and your own Python instead of the tools folder. Only for setups that already have them: the versions Upscale was tested with aren't used.",
  original: `What the Add sheet starts with for the original file. ${ADD_HELP.original}`,
  lossless: `What the Add and Rip sheets start with. ${ADD_HELP.lossless}`,
  watchFolder:
    "New videos in this folder, and in the folders below it, are added to the queue by themselves once they've finished copying. Videos already there when you choose it are left alone. Each is added once: to upscale one again, add it yourself. Blank turns it off.",
  watchProfile: "The profile videos from the watch folder get.",
  watchStart: "Starts the queue as soon as a new video is found. Off, new videos wait until you press Start.",
  parallelChunks:
    "How many pieces of an Anime AV1 job encode side by side. 2 or 3 can finish sooner on a CPU with many cores; compare the fps with 1 first. Topaz upscales have their own setting under Speed.",
  proteusAtOnce:
    "How many pieces of a Topaz upscale run side by side. Only a very fast graphics card gains from 2, and it needs twice the graphics memory. The speed test below measures it.",
  defaultPreset:
    "The AV1 encoder preset new Topaz upscales start with on this computer. Lower is slower, with smaller or better-looking files. The speed test below suggests one.",
  speedTest:
    "Times Proteus, the AV1 encoder and both together on this computer (about three minutes), then suggests settings. The queue must be stopped.",
  topazSetup:
    "Downloads and installs the Windows version of Topaz Video AI 7.1.5 with the Wine it needs, then opens it so you can sign in. No root needed.",
  topazSignIn: "Opens Topaz Video AI so you can sign in again. Close it when you're done.",
  makemkvInstall:
    "Downloads MakeMKV from makemkv.com and keeps it updated. Every download is checked against MakeMKV's signed hashes. You approve the install once.",
  makemkvCheck: "Reads the disc in the drive to see whether MakeMKV's trial or registration is still valid.",
  makemkvKey:
    "Your MakeMKV registration key or the current beta key. It goes straight to MakeMKV; Upscale doesn't store it.",
  libraryName: "The name shown for this library in the Rip sheet's Save to list.",
  libraryKind: "Whether this library holds movies or shows, which decides how ripped files are named.",
  libraryRemove: "Removes this library from the list. Nothing in the folder is touched.",
  libraryAdd: "Adds a folder of your Jellyfin library, such as Anime Shows or Movies, as a place to save rips.",
  ripDir:
    "Where MakeMKV writes each title before it's encoded (a Blu-ray film can be 30 GB or more). The raw rip is deleted after a checked encode. Blank uses the Temp folder.",
  tmdbToken:
    "A free API Read Access Token from themoviedb.org → Settings → API. It lets the Rip sheet suggest names, years and episode titles.",
  keepLanguages:
    "Language codes the Rip sheet starts with ticked, e.g. eng, jpn, spa. Each disc can still add or drop any.",
  refreshTools: "Checks which tools are installed and their versions again.",
  updateTools:
    "Installs any missing tools and the versions this Upscale release was tested with, then runs the self-tests. vs-mlrt alone is several GB.",
  checkUpdates:
    "Asks GitHub whether a newer Upscale release is out. It also checks by itself each time the app starts.",
  installUpdate:
    "Downloads the new version, checks its signature, installs it and restarts Upscale. The queue and settings are kept; finish or pause encodes first.",
  save: "Saves these settings. New jobs use them; jobs already in the queue keep the options they were added with.",
} as const;
