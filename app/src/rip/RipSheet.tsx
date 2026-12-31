import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import {
  api,
  folderLabel,
  PROFILE_LABELS,
  type Disc,
  type DiscChoice,
  type LibraryFolder,
  type LibraryKind,
  type ProfileId,
  type ProteusPreset,
  type ShowInfo,
  type TmdbMatch,
  type TmdbSeason,
} from "../lib/api";
import { PROFILE_HELP, PROFILE_NOTE, PROFILE_SUMMARY, RIP_HELP } from "../lib/help";
import { ProfileLabel } from "../lib/ProfileLabel";
import { InfoMark, Tip } from "../lib/Tip";
import { usesTopaz } from "../queue/options";
import { normal, presetNamed } from "../queue/proteus";
import { useQueue } from "../queue/store";
import { episodeNumbers, fileStem, gigabytes, minutes, queryFromDiscName, sharedName, shortPath } from "./names";

const input =
  "w-full rounded border border-neutral-300 bg-white px-2 py-1 text-sm dark:border-neutral-600 dark:bg-neutral-800";
const label = "mb-1 block text-sm text-neutral-600 dark:text-neutral-300";
/** The "Choose a folder…" entry in Save to. */
const CHOOSE = "::choose-folder::";

/** What the sheet starts with, from Settings. */
export interface RipDefaults {
  folders: LibraryFolder[];
  languages: string[];
  profile: ProfileId;
  /** Settings' choice for lossless audio. */
  dropLossless?: boolean;
  /** Settings' AV1 preset for Topaz upscales; null = the engine's. */
  preset?: number | null;
  proteusPresets?: ProteusPreset[];
  /** MakeMKV may rip: registered or in its trial. */
  canRip: boolean;
}

/** The Rip sheet: what to rip, its Jellyfin name, the languages and the profile. */
export function RipSheet({ disc, choice, defaults }: { disc: Disc; choice: DiscChoice; defaults: RipDefaults }) {
  const close = () => useQueue.getState().setPendingDisc(null);
  const { selection } = choice;

  const [ticked, setTicked] = useState(() => new Set(selection.picks.filter((p) => p.ticked).map((p) => p.index)));
  const [kind, setKind] = useState<LibraryKind>(selection.kind === "movie" ? "movies" : "shows");
  const foldersOf = (k: LibraryKind) => defaults.folders.filter((f) => f.kind === k);
  const libraryOf = (path: string) => defaults.folders.find((f) => f.path === path);
  const [folder, setFolder] = useState(() => (foldersOf(kind)[0] ?? defaults.folders[0])?.path ?? "");
  /** Folders picked with "Choose a folder…" for this rip only. */
  const [custom, setCustom] = useState<string[]>([]);

  const [query, setQuery] = useState(() => queryFromDiscName(disc.name));
  const [results, setResults] = useState<TmdbMatch[]>([]);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [match, setMatch] = useState<TmdbMatch | null>(null);
  const [name, setName] = useState(() => queryFromDiscName(disc.name));
  const [year, setYear] = useState("");
  const [seasons, setSeasons] = useState<TmdbSeason[]>([]);
  const [suggested, setSuggested] = useState<ShowInfo | null>(null);
  const [seasonEdit, setSeasonEdit] = useState<string | null>(null);
  const [episodeEdit, setEpisodeEdit] = useState<string | null>(null);
  const [episodeNames, setEpisodeNames] = useState<[number, string][]>([]);
  const [names, setNames] = useState<{ index: number; path: string }[]>([]);
  /** Per title: an episode number or a file name typed in its row, for discs out of order. */
  const [fixes, setFixes] = useState<Record<number, { episode?: string; fileName?: string }>>({});
  const [editing, setEditing] = useState<number | null>(null);

  const present = choice.languages;
  const [langs, setLangs] = useState(() => new Set(defaults.languages.filter((l) => present.some((p) => p.code === l))));
  const [keepAll, setKeepAll] = useState(false);
  const [ripOnly, setRipOnly] = useState(false);
  const [dropLossless, setDropLossless] = useState(defaults.dropLossless ?? false);
  const [profile, setProfile] = useState<ProfileId>(defaults.profile);

  // The Proteus settings saved for this show, as in the Add sheet
  const proteus = usesTopaz(profile) ? presetNamed(defaults.proteusPresets ?? [], name) : undefined;
  const topazFilter = proteus && normal(proteus.filter);

  const yearNum = /^\d{4}$/.test(year) ? Number(year) : null;
  const season = seasonEdit !== null ? Number(seasonEdit) || 0 : (suggested?.season ?? 1);
  const firstEpisode = episodeEdit !== null ? Number(episodeEdit) || 1 : (suggested?.episode ?? 1);
  const order = useMemo(() => selection.picks.filter((p) => ticked.has(p.index)), [selection, ticked]);
  const counted = useMemo(
    () => episodeNumbers(order.map((p) => ({ index: p.index, double: p.role === "doubleEpisode" })), firstEpisode),
    [order, firstEpisode],
  );
  const fix = (i: number, change: { episode?: string; fileName?: string }) =>
    setFixes((f) => ({ ...f, [i]: { ...f[i], ...change } }));
  const unfix = (i: number) =>
    setFixes((f) => Object.fromEntries(Object.entries(f).filter(([k]) => Number(k) !== i)));

  // TMDB search, a moment after typing stops
  useEffect(() => {
    if (!query.trim()) return;
    const t = setTimeout(() => {
      api
        .tmdbSearch(query)
        .then((r) => {
          setResults(r);
          setSearchError(null);
        })
        .catch((e) => setSearchError(String(e)));
    }, 400);
    return () => clearTimeout(t);
  }, [query]);

  // A show's seasons, for rolling over to the next season
  useEffect(() => {
    if (match?.kind !== "show") return;
    let current = true;
    api.tmdbShow(match.id).then((s) => current && setSeasons(s)).catch(() => {});
    return () => {
      current = false;
    };
  }, [match]);

  // Where the show is in the library and the first episode to suggest
  useEffect(() => {
    if (kind !== "shows" || !folder || !name.trim()) return;
    let current = true;
    api.libraryShow(folder, name, yearNum, seasons).then((s) => current && setSuggested(s));
    return () => {
      current = false;
    };
  }, [kind, folder, name, yearNum, seasons]);

  // Episode titles for the season
  useEffect(() => {
    if (match?.kind !== "show" || kind !== "shows") return;
    let current = true;
    api
      .tmdbSeason(match.id, season)
      .then((eps) => current && setEpisodeNames(eps.map((e) => [e.number, e.name])))
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [match, kind, season]);

  // The file each ticked title will become
  const request = useMemo(
    () => ({
      root: folder,
      kind,
      name,
      year: yearNum,
      season,
      firstEpisode,
      titles: order.map((p) => {
        const f = fixes[p.index];
        const episode = kind === "shows" && f?.episode && /^\d+$/.test(f.episode) ? Number(f.episode) : 0;
        const fileName = f?.fileName?.trim();
        return {
          index: p.index,
          double: p.role === "doubleEpisode",
          ...(episode > 0 ? { episode } : {}),
          ...(fileName ? { fileName } : {}),
        };
      }),
      episodeNames,
    }),
    [folder, kind, name, yearNum, season, firstEpisode, order, episodeNames, fixes],
  );
  useEffect(() => {
    if (!folder || !name.trim()) return;
    let current = true;
    api.libraryNames(request).then((n) => current && setNames(n));
    return () => {
      current = false;
    };
  }, [request, folder, name]);

  const [ripError, setRipError] = useState<string | null>(null);
  const titleOf = (i: number) => disc.titles.find((t) => t.index === i);
  const nameOf = (i: number) => names.find((n) => n.index === i)?.path;
  // Two titles mustn't be saved under one name, which a typed episode number can cause
  const shared = sharedName(order.map((p) => nameOf(p.index)).filter((n): n is string => !!n));
  const ready =
    defaults.canRip && ticked.size > 0 && !!folder && !!name.trim() && names.length === ticked.size && !shared;
  const rip = async () => {
    const keep = keepAll ? ["all"] : [...langs, "und"];
    try {
      await api.ripStart({
        source: disc.source ?? "",
        titles: order.map((p) => ({
          index: p.index,
          target: nameOf(p.index) ?? "",
          bytes: titleOf(p.index)?.bytes ?? 0,
        })),
        options: {
          Content: profile,
          KeepLanguages: keep,
          ...(dropLossless ? { DropLossless: true } : {}),
          ...(topazFilter ? { TopazFilter: topazFilter } : {}),
          ...(usesTopaz(profile) && defaults.preset != null ? { Preset: defaults.preset } : {}),
        },
        ripOnly,
      });
      close();
    } catch (e) {
      setRipError(String(e instanceof Error ? e.message : e));
    }
  };

  const choose = (m: TmdbMatch) => {
    setMatch(m);
    setName(m.name);
    setYear(m.year ? String(m.year) : "");
    const k: LibraryKind = m.kind === "movie" ? "movies" : "shows";
    if (k !== kind) switchKind(k);
  };
  // The type decides how files are named. A library category of the other type is swapped for
  // one of this type; a folder chosen for this rip stays.
  const switchKind = (k: LibraryKind) => {
    setKind(k);
    const lib = libraryOf(folder);
    if (lib && lib.kind !== k && foldersOf(k)[0]) setFolder(foldersOf(k)[0].path);
  };
  const chooseFolder = async (value: string) => {
    if (value !== CHOOSE) {
      setFolder(value);
      const lib = libraryOf(value);
      if (lib) setKind(lib.kind);
      return;
    }
    const dir = await open({ directory: true, defaultPath: folder || undefined });
    if (typeof dir === "string") {
      setCustom((c) => (c.includes(dir) || libraryOf(dir) ? c : [...c, dir]));
      chooseFolder(dir);
    }
  };
  const toggle = (set: Set<string | number>, v: string | number) => {
    const next = new Set(set);
    if (next.has(v)) next.delete(v);
    else next.add(v);
    return next;
  };

  return (
    <div className="fixed inset-0 z-10 flex items-center justify-center bg-black/40" role="dialog" aria-label="Rip disc">
      <div className="max-h-[92vh] w-[44rem] overflow-auto rounded-lg bg-white p-5 shadow-xl dark:bg-neutral-900">
        <h2 className="text-base font-semibold">Rip disc</h2>
        <p className="mt-1 text-sm text-neutral-500">
          {disc.name} · {selection.summary}
        </p>

        <section className="mt-4" aria-label="Titles">
          <table className="w-full text-left text-sm">
            <tbody>
              {selection.picks.map((p) => {
                const t = titleOf(p.index);
                const target = ticked.has(p.index) ? nameOf(p.index) : undefined;
                const f = fixes[p.index];
                const changed = !!f && (f.episode !== undefined || !!f.fileName?.trim());
                const clash = !!target && order.filter((o) => nameOf(o.index)?.toLowerCase() === target.toLowerCase()).length > 1;
                return (
                  <tr key={p.index} className="border-t border-neutral-200 align-top dark:border-neutral-800">
                    <td className="py-1 pr-2">
                      <Tip text={RIP_HELP.title} as="span" className="inline-block">
                        <input
                          type="checkbox"
                          aria-label={`Title ${p.index}`}
                          checked={ticked.has(p.index)}
                          onChange={() => setTicked((s) => toggle(s, p.index) as Set<number>)}
                        />
                      </Tip>
                    </td>
                    <td className="py-1 pr-3 whitespace-nowrap text-neutral-500">Title {p.index}</td>
                    <td className="py-1 pr-3 whitespace-nowrap">{t ? minutes(t.seconds) : ""}</td>
                    <td className="py-1 pr-3 whitespace-nowrap text-neutral-500">{t ? gigabytes(t.bytes) : ""}</td>
                    <td className="py-1">
                      {p.reason}
                      {target && (
                        <span className="flex items-baseline gap-2 text-xs">
                          <span className={`break-all ${clash ? "text-red-600" : "text-blue-700 dark:text-blue-300"}`}>
                            → {shortPath(target)}
                          </span>
                          {changed && !clash && <span className="shrink-0 text-neutral-500">(changed)</span>}
                          <Tip text={RIP_HELP.rename} as="span" className="shrink-0">
                            <button
                              type="button"
                              aria-label={`Rename title ${p.index}`}
                              aria-expanded={editing === p.index}
                              onClick={() => setEditing(editing === p.index ? null : p.index)}
                              className="text-neutral-500 underline hover:text-neutral-800 dark:hover:text-neutral-200"
                            >
                              {editing === p.index ? "Done" : "Rename"}
                            </button>
                          </Tip>
                        </span>
                      )}
                      {clash && <span className="block text-xs text-red-600">Another title has this name too.</span>}
                      {target && editing === p.index && (
                        <div className="mt-1 flex items-end gap-2">
                          {kind === "shows" && (
                            <Tip text={RIP_HELP.episode}>
                            <label className="text-xs text-neutral-500">
                              Episode
                              <input
                                className={`${input} w-16`}
                                inputMode="numeric"
                                aria-label={`Episode for title ${p.index}`}
                                value={f?.episode ?? String(counted.get(p.index) ?? "")}
                                onChange={(e) => fix(p.index, { episode: e.target.value })}
                              />
                            </label>
                            </Tip>
                          )}
                          <Tip text={RIP_HELP.fileName} className="flex-1">
                          <label className="block text-xs text-neutral-500">
                            File name
                            <input
                              className={input}
                              aria-label={`File name for title ${p.index}`}
                              placeholder={fileStem(target)}
                              value={f?.fileName ?? ""}
                              onChange={(e) => fix(p.index, { fileName: e.target.value })}
                            />
                          </label>
                          </Tip>
                          {changed && (
                            <button
                              type="button"
                              onClick={() => unfix(p.index)}
                              className="rounded px-2 py-1 text-xs hover:bg-neutral-100 dark:hover:bg-neutral-800"
                            >
                              Reset
                            </button>
                          )}
                        </div>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </section>

        <section className="mt-4 grid grid-cols-2 gap-3" aria-label="Name">
          <Tip text={RIP_HELP.search} className="col-span-2">
            <label className="block text-sm">
              <span className={label}>
                Search TMDB
                <InfoMark />
              </span>
              <input className={input} value={query} onChange={(e) => setQuery(e.target.value)} />
            </label>
          </Tip>
          {searchError && <p className="col-span-2 text-xs text-amber-700">{searchError}</p>}
          {results.length > 0 && (
            <ul className="col-span-2 max-h-36 overflow-auto rounded border border-neutral-200 text-sm dark:border-neutral-700" aria-label="Search results">
              {results.slice(0, 8).map((m) => (
                <li key={`${m.kind}-${m.id}`}>
                  <button
                    type="button"
                    onClick={() => choose(m)}
                    className={`w-full px-2 py-1 text-left hover:bg-neutral-100 dark:hover:bg-neutral-800 ${match?.id === m.id ? "bg-blue-50 dark:bg-blue-950" : ""}`}
                  >
                    {m.name}
                    {m.year ? ` (${m.year})` : ""} · {m.kind === "movie" ? "Movie" : "TV"}
                    {m.overview && <span className="block truncate text-xs text-neutral-500">{m.overview}</span>}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <Tip text={RIP_HELP.name}>
            <label className="block text-sm">
              <span className={label}>
                Name
                <InfoMark />
              </span>
              <input className={input} value={name} onChange={(e) => setName(e.target.value)} />
            </label>
          </Tip>
          <Tip text={RIP_HELP.year}>
            <label className="block text-sm">
              <span className={label}>
                Year
                <InfoMark />
              </span>
              <input className={input} inputMode="numeric" value={year} onChange={(e) => setYear(e.target.value)} />
            </label>
          </Tip>
          <Tip text={RIP_HELP.type}>
          <div className="block text-sm" role="radiogroup" aria-label="Type">
            <span className={label}>
              Type
              <InfoMark />
            </span>
            {(["movies", "shows"] as LibraryKind[]).map((k) => (
              <label key={k} className="mr-4 inline-flex items-center gap-1">
                <input type="radio" name="kind" checked={kind === k} onChange={() => switchKind(k)} />
                {k === "movies" ? "Movie" : "Show"}
              </label>
            ))}
          </div>
          </Tip>
          <Tip text={RIP_HELP.saveTo}>
          <label className="block text-sm">
            <span className={label}>
              Save to
              <InfoMark />
            </span>
            <select className={input} value={folder} onChange={(e) => chooseFolder(e.target.value)}>
              {!folder && <option value="">Pick a library or a folder</option>}
              {defaults.folders.length > 0 && (
                <optgroup label="Libraries">
                  {defaults.folders.map((f) => (
                    <option key={f.path} value={f.path}>
                      {folderLabel(f)} · {f.kind === "movies" ? "Movies" : "Shows"}
                    </option>
                  ))}
                </optgroup>
              )}
              {custom.length > 0 && (
                <optgroup label="This rip">
                  {custom.map((c) => (
                    <option key={c} value={c}>
                      {c}
                    </option>
                  ))}
                </optgroup>
              )}
              <option value={CHOOSE}>Choose a folder…</option>
            </select>
          </label>
          </Tip>
          {kind === "shows" && (
            <>
              <Tip text={RIP_HELP.season}>
                <label className="block text-sm">
                  <span className={label}>
                    Season
                    <InfoMark />
                  </span>
                  <input className={input} inputMode="numeric" value={seasonEdit ?? String(season)} onChange={(e) => setSeasonEdit(e.target.value)} />
                </label>
              </Tip>
              <Tip text={RIP_HELP.firstEpisode}>
              <label className="block text-sm">
                <span className={label}>
                  First episode
                  <InfoMark />
                </span>
                <input className={input} inputMode="numeric" value={episodeEdit ?? String(firstEpisode)} onChange={(e) => setEpisodeEdit(e.target.value)} />
                {suggested?.layout.last && episodeEdit === null && (
                  <span className="mt-0.5 block text-xs text-neutral-500">
                    The library has up to S{String(suggested.layout.last[0]).padStart(2, "0")}E{String(suggested.layout.last[1]).padStart(2, "0")}
                  </span>
                )}
              </label>
              </Tip>
            </>
          )}
        </section>

        <section className="mt-4" aria-label="Languages">
          <span className={label}>Languages to keep</span>
          <div className="flex flex-wrap gap-2">
            <Tip text={RIP_HELP.keepAll} as="span" className="inline-block">
              <button
                type="button"
                aria-pressed={keepAll}
                onClick={() => setKeepAll((k) => !k)}
                className={`rounded-full border px-3 py-0.5 text-sm ${keepAll ? "border-blue-600 bg-blue-50 text-blue-700 dark:bg-blue-950 dark:text-blue-200" : "border-neutral-300 dark:border-neutral-600"}`}
              >
                Keep all
              </button>
            </Tip>
            {present.map((l) => {
              const on = keepAll || langs.has(l.code);
              return (
                <Tip key={l.code} text={RIP_HELP.language} as="span" className="inline-block">
                  <button
                    type="button"
                    aria-pressed={on}
                    disabled={keepAll}
                    onClick={() => setLangs((s) => toggle(s, l.code) as Set<string>)}
                    className={`rounded-full border px-3 py-0.5 text-sm disabled:opacity-60 ${on ? "border-blue-600 bg-blue-50 text-blue-700 dark:bg-blue-950 dark:text-blue-200" : "border-neutral-300 dark:border-neutral-600"}`}
                  >
                    {l.name}
                  </button>
                </Tip>
              );
            })}
          </div>
        </section>

        <Tip text={RIP_HELP.dropLossless} className="mt-3 block">
        <label className="flex items-start gap-2 text-sm">
          <input
            type="checkbox"
            className="mt-0.5"
            checked={dropLossless}
            onChange={(e) => setDropLossless(e.target.checked)}
          />
          <span>
            Drop lossless audio once the DD+ track is made
            <InfoMark />
            <span className="block text-xs text-neutral-500">DTS, DTS-HD, FLAC and PCM tracks are dropped once their DD+ track is made (or already in the file). TrueHD and Atmos are always kept. The default is in Settings.</span>
          </span>
        </label>
        </Tip>

        <section className="mt-4" aria-label="Profile">
          <span className={label}>Profile</span>
          <div className="grid grid-cols-5 gap-2" role="radiogroup" aria-label="Profile">
            {(Object.keys(PROFILE_LABELS) as ProfileId[]).map((p) => (
              <Tip key={p} text={PROFILE_HELP[p]}>
                <button
                  type="button"
                  role="radio"
                  aria-checked={profile === p}
                  onClick={() => setProfile(p)}
                  className={`h-full w-full rounded border px-2 py-1.5 text-xs leading-tight font-medium ${profile === p ? "border-blue-600 bg-blue-50 text-blue-700 dark:bg-blue-950 dark:text-blue-200" : "border-neutral-300 dark:border-neutral-600"}`}
                >
                  <ProfileLabel id={p} />
                </button>
              </Tip>
            ))}
          </div>
          <p className="mt-2 text-sm text-neutral-700 dark:text-neutral-200" aria-live="polite">
            {PROFILE_SUMMARY[profile]}
          </p>
          {topazFilter && (
            <p className="mt-1 text-sm">
              Proteus preset: <span className="font-medium">{proteus?.name}</span>
            </p>
          )}
          <p className="mt-0.5 text-xs text-neutral-500">{PROFILE_NOTE}</p>
        </section>

        <Tip text={RIP_HELP.ripOnly} className="mt-4 block">
        <label className="flex items-start gap-2 text-sm">
          <input type="checkbox" className="mt-0.5" checked={ripOnly} onChange={(e) => setRipOnly(e.target.checked)} />
          <span>
            Rip only, encode on another computer
            <InfoMark />
            <span className="block text-xs text-neutral-500">
              Each raw rip is saved in its library folder under the names above, and nothing is encoded here. On the
              computer that encodes, add that folder with Replace original. Languages and profile apply only if you
              Re-run a title here.
            </span>
          </span>
        </label>
        </Tip>

        <div className="mt-5 flex items-center justify-end gap-2">
          <span className="mr-auto text-xs text-neutral-500">
            {!defaults.canRip ? (
              <span className="text-red-600">Register MakeMKV in Settings → Ripping to rip discs.</span>
            ) : ripError ? (
              <span className="text-red-600">{ripError}</span>
            ) : shared ? (
              <span className="text-red-600">Two titles would be saved as {shared}: change one of them.</span>
            ) : !folder ? (
              "Pick where it goes: a library from Settings → Ripping, or Choose a folder…"
            ) : ripOnly ? (
              "Each title is saved to the library as soon as it's ripped."
            ) : (
              "Each title starts encoding as soon as it's ripped."
            )}
          </span>
          <button type="button" className="rounded px-3 py-1.5 text-sm hover:bg-neutral-100 dark:hover:bg-neutral-800" onClick={close}>
            Close
          </button>
          <button
            type="button"
            disabled={!ready}
            onClick={rip}
            className="rounded bg-blue-600 px-3 py-1.5 text-sm font-medium text-white disabled:opacity-40"
          >
            {ripOnly ? "Rip only" : "Rip"} {ticked.size} {ticked.size === 1 ? "title" : "titles"}
          </button>
        </div>
      </div>
    </div>
  );
}
