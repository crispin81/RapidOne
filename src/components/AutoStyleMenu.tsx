import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Download, FolderPlus, Plus, Sparkles, Upload, X } from "lucide-react";
import type { AutoStyle } from "../api";

/**
 * One photo, every photo, every photo levelled too (one render each), or The Works: every photo
 * levelled and then given a People mask on its subject (Chris, 20 Dec).
 */
export type AutoStyleScope = "photo" | "all" | "all-straighten" | "works";

interface Props {
  styles: AutoStyle[];
  /** No folder open: styles can't be applied (training still works). */
  applyDisabled: boolean;
  /** The Works shows only where the People mask does (both are hidden together in Astro mode). */
  works: boolean;
  /** The People mask all-photos run is already going: The Works waits for it to finish. */
  worksBusy?: boolean;
  /** "Applying style 12/120" or "Training: reading 40%" while running, else null. */
  progress: string | null;
  /** How far it is (0-1), filling the button; null while a stage has no count. */
  fraction?: number | null;
  onApply: (style: AutoStyle, scope: AutoStyleScope) => void;
  /** Train Style: a new style from folders of edited RAWs. */
  onTrain: (name: string, folders: string[]) => void;
  /** Increase training: more folders added to a style, retrained on all. */
  onIncrease: (style: AutoStyle, folders: string[]) => void;
  /** Import styles: style files (.json) exported from RapidOne, e.g. on another computer. */
  onImport: (files: string[]) => void;
  /** Export a style: its file copied into a folder. */
  onExport: (style: AutoStyle, folder: string) => void;
  /** Export styles: every style's file copied into one folder. */
  onExportAll: (folder: string) => void;
}

const plural = (n: number, word: string) => `${n.toLocaleString()} ${word}${n === 1 ? "" : "s"}`;

async function pickFolders(title: string): Promise<string[]> {
  const chosen = await open({ directory: true, multiple: true, title });
  if (!chosen) return [];
  return (Array.isArray(chosen) ? chosen : [chosen]).map((f) => f.replace(/\\/g, "/"));
}

/**
 * Style: Apply Style sets the style's look, then each photo's white balance,
 * tint and exposure as the photographer would, learned from their own edits.
 * Train Style makes a style from folders of edited RAWs (named first);
 * Increase training (+ beside a style) adds more folders to one.
 * All + straighten also levels each photo as it goes (this photo's own Auto level and
 * keystone are in the Keystone panel); The Works does that, then finds the person in each photo
 * with a People mask, as the People mask all-photos button does.
 */
export default function AutoStyleMenu({
  styles,
  applyDisabled,
  works,
  worksBusy = false,
  progress,
  fraction = null,
  onApply,
  onTrain,
  onIncrease,
  onImport,
  onExport,
  onExportAll,
}: Props) {
  const [open_, setOpen] = useState(false);
  const [training, setTraining] = useState(false);
  const [name, setName] = useState("");
  const [folders, setFolders] = useState<string[]>([]);
  const ref = useRef<HTMLDivElement>(null);
  // The folder dialog is open: a click outside then isn't a reason to close.
  const picking = useRef(false);

  useEffect(() => {
    if (!open_) return;
    const onDown = (e: PointerEvent) => {
      if (!picking.current && ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("pointerdown", onDown);
    return () => window.removeEventListener("pointerdown", onDown);
  }, [open_]);

  const pick = async (title: string) => {
    picking.current = true;
    try {
      return await pickFolders(title);
    } finally {
      picking.current = false;
    }
  };

  const apply = (style: AutoStyle, scope: AutoStyleScope) => {
    setOpen(false);
    onApply(style, scope);
  };

  const addFolders = async () => {
    const more = await pick("Folders of your edited RAWs (.xmp edits or RapidOne edits)");
    setFolders((f) => [...f, ...more.filter((m) => !f.includes(m))]);
  };

  const increase = async (style: AutoStyle) => {
    const more = await pick(`More edited folders for "${style.name}"`);
    if (more.length === 0) return;
    setOpen(false);
    onIncrease(style, more);
  };

  const exportStyle = async (style: AutoStyle) => {
    picking.current = true;
    let folder: string | string[] | null;
    try {
      folder = await open({ directory: true, multiple: false, title: `Folder to export "${style.name}" to` });
    } finally {
      picking.current = false;
    }
    if (typeof folder !== "string") return;
    setOpen(false);
    onExport(style, folder.replace(/\\/g, "/"));
  };

  const importStyles = async () => {
    picking.current = true;
    let chosen: string | string[] | null;
    try {
      chosen = await open({ multiple: true, title: "Style files to import", filters: [{ name: "RapidOne styles (.json)", extensions: ["json", "JSON"] }] });
    } finally {
      picking.current = false;
    }
    const files = typeof chosen === "string" ? [chosen] : (chosen ?? []);
    if (files.length === 0) return;
    setOpen(false);
    onImport(files);
  };

  const exportAll = async () => {
    picking.current = true;
    let folder: string | string[] | null;
    try {
      folder = await open({ directory: true, multiple: false, title: "Folder to export your styles to" });
    } finally {
      picking.current = false;
    }
    if (typeof folder !== "string") return;
    setOpen(false);
    onExportAll(folder.replace(/\\/g, "/"));
  };

  const train = () => {
    setOpen(false);
    setTraining(false);
    onTrain(name.trim(), folders);
    setName("");
    setFolders([]);
  };

  const busy = progress;
  const nameTaken = styles.some((s) => s.name.trim().toLowerCase() === name.trim().toLowerCase());

  return (
    <div className="topbar__menu" ref={ref}>
      <button
        type="button"
        className={busy ? "is-on autostyle__button--busy" : undefined}
        disabled={Boolean(busy)}
        onClick={() => setOpen((o) => !o)}
        title="Style: your look, plus white balance and exposure as you'd set them, learned from your own edits (and every photo levelled, and its people found with a People mask, if you like)"
        aria-label="Style"
      >
        {/* Its name shows (the other tools are icons only), as Export's does. */}
        {/* While it runs, the button fills left to right as the progress bars do (Chris, 12 Nov). */}
        {busy && (
          <span
            className={`autostyle__fill${fraction == null ? " autostyle__fill--unknown" : ""}`}
            style={fraction == null ? undefined : { width: `${Math.round(Math.min(1, Math.max(0, fraction)) * 100)}%` }}
            aria-hidden="true"
          />
        )}
        <Sparkles size={14} className="autostyle__label" /> <span className="autostyle__label">{busy ?? "Teach / apply look"}</span>
      </button>
      {open_ && (
        <div className="topbar__dropdown autostyle__menu" role="menu">
          <p className="autostyle__heading">Apply Style</p>
          {styles.length === 0 && <p className="autostyle__empty">No styles yet: train one from folders of your edits.</p>}
          {styles.map((s) => (
            <div key={s.path} className="autostyle__style">
              {/* Name, then what it learned from with + (more training) beside it. */}
              <div className="autostyle__info">
                <span className="autostyle__name" title={s.name}>
                  {s.name}
                </span>
                <span className="autostyle__count">
                  {s.photos > 0 && (
                    <small>
                      {plural(s.photos, "photo")}, {plural(s.shoots, "shoot")}
                    </small>
                  )}
                  <button
                    type="button"
                    className="autostyle__increase"
                    disabled={s.photos === 0}
                    onClick={() => void increase(s)}
                    title={
                      s.photos === 0
                        ? "This style was made before styles kept their training photos: train a new one to add to it"
                        : `Increase training: add more edited folders to "${s.name}" and retrain`
                    }
                    aria-label={`Increase training for ${s.name}`}
                  >
                    <Plus size={12} />
                  </button>
                  <button
                    type="button"
                    className="autostyle__increase"
                    onClick={() => void exportStyle(s)}
                    title={`Export "${s.name}": copy it into a folder, as a backup or to use on another computer (bring it in with Import style preset)`}
                    aria-label={`Export ${s.name}`}
                  >
                    <Upload size={12} />
                  </button>
                </span>
              </div>
              <button type="button" disabled={applyDisabled} onClick={() => apply(s, "all")} title="All: apply this style to every photo in the folder">
                All
              </button>
              <button
                type="button"
                disabled={applyDisabled}
                onClick={() => apply(s, "all-straighten")}
                title="All + straighten: apply this style to every photo in the folder and level each one (cropping out the white the turn uncovers)"
              >
                All + straighten
              </button>
              {works && (
                <button
                  type="button"
                  disabled={applyDisabled || worksBusy}
                  onClick={() => apply(s, "works")}
                  title="The Works: apply this style to every photo in the folder, level each one, then find the person in each photo with a People mask (its Exposure and Contrast are in the main panel, Shift+P)"
                >
                  The Works
                </button>
              )}
            </div>
          ))}
          {!training ? (
            <>
              <button type="button" className="autostyle__train" onClick={() => setTraining(true)} title="Learn a new style from folders of your edited photos">
                Train new style…
              </button>
              <button
                type="button"
                className="autostyle__train autostyle__train--import"
                onClick={() => void importStyles()}
                title="Bring in styles exported from RapidOne (.json), e.g. from another computer. A name already taken comes in as “(imported)”, so nothing is replaced"
              >
                <Download size={13} /> Import style preset…
              </button>
              <button
                type="button"
                className="autostyle__train autostyle__train--import"
                disabled={styles.length === 0}
                onClick={() => void exportAll()}
                title={
                  styles.length === 0
                    ? "No styles to export yet: train one first"
                    : "Copy every style into a folder, as a backup or to use on another computer (bring them in with Import style preset). The upload icon beside a style exports just that one"
                }
              >
                <Upload size={13} /> Export style preset…
              </button>
            </>
          ) : (
            <div className="autostyle__form">
              <p className="autostyle__heading">Train new style</p>
              <input
                type="text"
                value={name}
                autoFocus
                placeholder="Style name, e.g. Weddings"
                onChange={(e) => setName(e.currentTarget.value)}
                onKeyDown={(e) => e.stopPropagation()}
              />
              {nameTaken && <p className="autostyle__warn">A style with that name exists: use + beside it to add to it.</p>}
              {folders.map((f) => (
                <div key={f} className="autostyle__folder" title={f}>
                  <span>{f.split("/").slice(-2).join("/")}</span>
                  <button type="button" onClick={() => setFolders((all) => all.filter((x) => x !== f))} aria-label={`Remove ${f}`}>
                    <X size={11} />
                  </button>
                </div>
              ))}
              <button type="button" onClick={() => void addFolders()} title="Folders of RAWs you edited, with .xmp or RapidOne edits (only edited RAWs are used, each with the edit Edit opens it with)">
                <FolderPlus size={13} /> {folders.length ? "Add more folders" : "Choose folders of your edits"}
              </button>
              <p className="autostyle__hint">One shoot per folder is fine; more shoots make it better (10-20 is ideal). Masks are ignored.</p>
              <div className="autostyle__actions">
                <button type="button" onClick={() => setTraining(false)}>
                  Cancel
                </button>
                <button type="button" className="is-primary" disabled={!name.trim() || nameTaken || folders.length === 0} onClick={train}>
                  Train
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
