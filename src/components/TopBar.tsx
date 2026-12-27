import type { ReactNode } from "react";
import { Crop, Download, Eraser, Play, FileInput, Lasso, Merge, FolderOpen, House, Image as ImageIcon, Layers, LayoutGrid, RotateCcw, RotateCw } from "lucide-react";
import { MasksIcon } from "./GradientIcons";
import { PROFILES, userProfileId, userProfileName, type ProfileId, type UserProfile } from "../api";
import ModeSwitch, { MODES, type Mode } from "./ModeSwitch";
import PluginMenu from "./PluginMenu";
import { FlyThroughIcon } from "./FlyThroughDialog";
import { keyLabel } from "../macKeys";

interface Props {
  folder: string | null;
  /** The current photo's profile. */
  profile: ProfileId;
  profileEnabled: boolean;
  /** On a finished picture the menu can put a profile on top (astro Edit, ASTRO_ADDS): the one on it, or "asIs". */
  profileOnFinished?: ProfileId | "asIs";
  /** The current photo is a finished picture (TIFF, JPEG, FITS): it renders as it is, so the menu
   *  shows only "As is" (Chris, 20 Dec 2026). */
  finishedPicture?: boolean;
  /** Adobe's profiles are installed, so Adobe Color is offered. */
  adobeAvailable: boolean;
  /** Profiles the user added (Documents/RapidOne/Profiles), and Add your own profile…. */
  userProfiles: UserProfile[];
  onAddProfiles: () => void;
  /** The current photo's camera, so the menu can say which profiles cover it. */
  camera?: string;
  onOpenFolder: () => void;
  onProfileChange: (profile: ProfileId | "asIs") => void;
  /** The Presets menu (PresetMenu), placed in the bar. */
  presetMenu: ReactNode;
  /** Lens corrections (LensMenu), placed in the bar. */
  lensMenu: ReactNode;
  /** Auto Style (white balance and exposure learned from the photographer's edits). */
  autoStyleMenu: ReactNode;
  /** Back to the start screen (with a folder open). */
  onHome: () => void;
  /** Cull | Edit | Retouch. The editing tools show only in Edit. */
  mode: Mode;
  /** On the home / opening screen: the bar stays, empty (no modes, no tools). */
  atHome: boolean;
  /** Where Retouch shows its toolbar, either side of the mode switch (its tab only). */
  retouchSlots: { left: (el: HTMLDivElement | null) => void; right: (el: HTMLDivElement | null) => void };
  onMode: (m: Mode) => void;
  /** The switch's tabs: Cull | Edit | Retouch, or Astro mode's Stack | Stretch | Edit. */
  modes?: { id: Mode; label: string }[];
  /** The crop tool: open (highlighted) and its toggle. */
  cropping: boolean;
  onCrop: () => void;
  /** The Remove tool is open. */
  removing: boolean;
  /** The panels are on Creative: Remove is greyed out. */
  removeOff: boolean;
  onRemove: () => void;
  /** Patch (Heal / Clone) open. */
  patching: boolean;
  onPatch: () => void;
  /** The masks (layers panel): open, and its toggle. */
  gradientTool: boolean;
  onGradient: () => void;
  /** Astro only, on Stretch's layered TIFF: the TIF layers panel, open, and its toggle (absent otherwise). */
  tifLayers?: { open: boolean; onToggle: () => void };
  /** Astro only, on Stretch's layered TIFF: the 3D Fly-through button (absent otherwise). */
  flyThrough?: { onOpen: () => void; disabled: boolean };
  homeEnabled: boolean;
  /** The Home button works though the tools don't (Astro's Edit with no photo yet). */
  homeAlways?: boolean;
  /** No Plugins button (hidden in Astro mode). */
  hidePlugins?: boolean;
  /** Astro mode: no Remove button (ASTRO_HIDES). */
  hideRemove?: boolean;
  /** The main pane shows the library (a grid of the photos) rather than the loupe. */
  library: boolean;
  onLibrary: (on: boolean) => void;
  /** Stretch: open one stacked file made elsewhere (a FITS or 32-bit TIFF). */
  onOpenFile?: () => void;
  /** Stretch's Import and merge (separate stacks, one per filter). */
  onMerge?: () => void;
  /** Stretch's rotate buttons (Chris, 22 Dec): a quarter turn left (-1) or right (1). */
  turn?: { onTurn: (by: 1 | -1) => void; disabled: boolean };
  /** Photos picked for export (0: just the open photo), and the Export button, which opens the Export
   *  dialog (there: selected or all shown, format, size, names). */
  selectedCount: number;
  exportEnabled: boolean;
  onExport: () => void;
  /** Timelapse: the switch in the middle is its own (Standard | Holy Grail), not a list of tabs. */
  centre?: ReactNode;
  /** Timelapse: Export's button reads Render and opens Render's dialog (Chris, 15 Dec: exactly the Export
   *  button, only the word changed). */
  render?: boolean;
  /** Timelapse: a Prepare button before Render (Chris, 16 Dec): blends the frames between the keyframes
   *  and brings their previews up to date. */
  prepare?: { onPrepare: () => void; disabled: boolean; busy: boolean };
}

export default function TopBar({
  onHome,
  mode,
  atHome,
  retouchSlots,
  onMode,
  modes = MODES,
  cropping,
  onCrop,
  removing,
  removeOff,
  onRemove,
  patching,
  onPatch,
  gradientTool,
  tifLayers,
  flyThrough,
  onGradient,
  homeEnabled,
  homeAlways = false,
  hidePlugins = false,
  hideRemove = false,
  library,
  onLibrary,
  onOpenFile,
  onMerge,
  turn,
  selectedCount,
  exportEnabled,
  onExport,
  centre,
  render = false,
  prepare,
  folder,
  profile,
  profileEnabled,
  profileOnFinished,
  finishedPicture = false,
  userProfiles,
  onAddProfiles,
  camera,
  onOpenFolder,
  onProfileChange,
  presetMenu,
  lensMenu,
  autoStyleMenu,
}: Props) {
  // A profile can go on top of this finished picture: camera profiles are for RAWs only, so just the looks.
  const onTop = finishedPicture ? profileOnFinished : undefined;
  const offered = onTop ? userProfiles.filter((u) => u.kind === "look") : userProfiles;
  // Working folder: in Edit and in Cull, in the same place. The folder's path shows on hover only, to
  // keep the bar clear (the loading bar is in the title bar).
  const folderButton = (
    <button
      type="button"
      onClick={onOpenFolder}
      title={folder ? `Working folder: ${folder}\nClick to choose another` : "Working folder: none open, click to choose one"}
      aria-label="Working folder"
    >
      <FolderOpen size={14} /> <span className="topbar__label">Working folder</span>
    </button>
  );
  return (
    <div className="topbar">
      <div className="topbar__side">
      {mode === "retouch" && !atHome && <div className="topbar__slot" ref={retouchSlots.left} />}
      {mode === "cull" && !atHome && folderButton}
      {mode === "stack" && !atHome && (
        // Astro's way back to the mode row (and to Photography) is the home screen.
        <button type="button" onClick={onHome} title="Home: back to the start screen" aria-label="Home">
          <House size={14} /> <span className="topbar__label">Home</span>
        </button>
      )}
      {(mode === "edit" || mode === "stretch") && !atHome && (
      <>
      <button type="button" onClick={onHome} disabled={mode === "edit" && !homeEnabled && !homeAlways} title="Home: back to the start screen" aria-label="Home">
        <House size={14} /> <span className="topbar__label">Home</span>
      </button>
      {/* Stretch has no working folder, only a working file (Chris, 10 Dec). */}
      {mode === "edit" && folderButton}
      {mode === "stretch" && onOpenFile && (
        <button type="button" onClick={onOpenFile} title="Working file: the stacked FITS to stretch (from RapidOne's Stack, Siril, a Seestar, a Dwarf…)" aria-label="Working file">
          <FileInput size={14} /> <span className="topbar__label">Working file</span>
        </button>
      )}
      {mode === "stretch" && onMerge && (
        <button type="button" onClick={onMerge} title="Import and merge: stacks you already have, one per filter (Ha, OIII, SII), lined up and put together by Combine" aria-label="Import and merge">
          <Merge size={14} /> <span className="topbar__label">Import and merge</span>
        </button>
      )}
      {/* Stretch (Chris, 1 Dec) shares Edit's library | loupe, not its profile or lens menus. */}
      {mode === "edit" && (
      <>
      {/* Profile first: every slider works on top of it (brief, section 5b). */}
      {finishedPicture && !profileOnFinished ? (
      <label className="topbar__profile" title={AS_IS_HINT}>
        <select aria-label="Profile" value="asIs" disabled>
          <option value="asIs">As is</option>
        </select>
      </label>
      ) : (
      <label className="topbar__profile" title={onTop === "asIs" ? AS_IS_PICK_HINT : onTop ? ON_TOP_HINT : profileHint(profile, userProfiles, camera)}>
        <select
          aria-label="Profile"
          value={onTop === "asIs" ? "asIs" : shownProfile(profile, userProfiles)}
          disabled={!profileEnabled}
          onChange={(e) => {
            const v = e.currentTarget.value;
            if (v === ADD_PROFILE) onAddProfiles();
            else onProfileChange(v as ProfileId | "asIs");
          }}
        >
          {onTop && (
            <option value="asIs" title={AS_IS_PICK_HINT}>
              As is
            </option>
          )}
          <optgroup label="Built in">
            {PROFILES.filter((p) => !p.needsAdobe).map((p) => (
              <option key={p.id} value={p.id} title={p.hint}>
                {p.label}
              </option>
            ))}
          </optgroup>
          {offered.length > 0 && (
            <optgroup label="Your profiles">
              {offered.map((u) => {
                const covers = onTop || !camera || u.cameras.some((c) => sameCamera(c, camera));
                return (
                  <option key={u.name} value={userProfileId(u.name)} title={onTop ? undefined : coverage(u)}>
                    {u.name}
                    {covers ? "" : " (not for this camera)"}
                  </option>
                );
              })}
            </optgroup>
          )}
          <option value={ADD_PROFILE}>Add your own profile…</option>
        </select>
      </label>
      )}
      {/* Lens corrections, beside the camera profile (both are what the photo starts from). */}
      {lensMenu}
      </>
      )}
      {/* Library (the photos as a grid, in place of the filmstrip) | Loupe (one photo). Not in Stretch, which
          works on one file (Chris, 10 Dec). */}
      {mode !== "stretch" && (
      <>
      <button
        type="button"
        className={library ? "is-on" : undefined}
        onClick={() => onLibrary(true)}
        disabled={!homeEnabled && !library}
        title="Library: the photos as a grid, with stars, picks, filters and All | Rated | Unrated"
        aria-label="Library"
      >
        <LayoutGrid size={14} /> <span className="topbar__label">Library</span>
      </button>
      <button
        type="button"
        className={!library ? "is-on" : undefined}
        onClick={() => onLibrary(false)}
        disabled={!homeEnabled && !library}
        title="Loupe: one photo, with the filmstrip"
        aria-label="Loupe"
      >
        <ImageIcon size={14} /> <span className="topbar__label">Loupe</span>
      </button>
      </>
      )}
      {/* The loupe's zoom (Fit, and the percentage to pick from), drawn here by the Viewer. */}
      <span className="topbar__zoom" id="topbar-zoom" />
      </>
      )}
      </div>
      {!atHome && (
        <div className="topbar__center">
          {centre ?? <ModeSwitch mode={mode} onMode={onMode} modes={modes} />}
          {/* Retouch's status line (starting the engine, progress, errors), beside the switch: no footer under the photo. */}
        </div>
      )}
      <div className="topbar__side topbar__side--right">
      {mode === "retouch" && !atHome && <div className="topbar__slot" ref={retouchSlots.right} />}
      {mode === "stretch" && !atHome && turn && (
        // As the crop tool's 90° button, in Astro's gold (teal on hover).
        <>
          <button type="button" className="topbar__turn" onClick={() => turn.onTurn(-1)} disabled={turn.disabled} title="Turn 90° anticlockwise (to the left): Edit opens the picture this way up. The stack's own file isn't changed" aria-label="Rotate left">
            <RotateCcw size={14} /> 90°
          </button>
          <button type="button" className="topbar__turn" onClick={() => turn.onTurn(1)} disabled={turn.disabled} title="Turn 90° clockwise (to the right): Edit opens the picture this way up. The stack's own file isn't changed" aria-label="Rotate right">
            <RotateCw size={14} /> 90°
          </button>
        </>
      )}
      {mode === "edit" && !atHome && (
      <>
      {/* Editing tools (moved up from the old strip left of the viewer). */}
      <button
        type="button"
        className={cropping ? "is-on" : undefined}
        onClick={onCrop}
        disabled={!homeEnabled && !cropping}
        title="Crop and straighten (R, or Shift+R from any panel; Enter or Esc: done)"
        aria-label="Crop"
      >
        <Crop size={14} />
      </button>
      {!hideRemove && (
        <button
          type="button"
          className={removing ? "is-on" : undefined}
          onClick={onRemove}
          disabled={removeOff || (!homeEnabled && !removing)}
          title={removeOff ? "Remove is off in Creative: switch to RAW to use it" : keyLabel("Erase (E): drag a box round an object, say what it is (optional), Enter; B: brush instead. Ctrl+E: remove by words. E or Esc: done")}
          aria-label="Remove"
        >
          <Eraser size={14} /> <span className="topbar__label">Remove</span>
        </button>
      )}
      <button
        type="button"
        className={patching ? "is-on" : undefined}
        onClick={onPatch}
        disabled={!homeEnabled && !patching}
        title="Patch (Q): draw round what to fix, drag it onto clean texture. Heal (texture, the tone from round it) or Clone (an exact copy). Q or Esc: done"
        aria-label="Patch"
      >
        <Lasso size={14} /> <span className="topbar__label">Patch</span>
      </button>
      {/* The masking tools, a group of their own with space either side. */}
      <span className="topbar__group topbar__group--masking">
        {tifLayers && (
          <button
            type="button"
            // Gold, wide, with its name, and first of the masking tools (Chris, 8 Dec: "more noticeable").
            className={`topbar__tiflayers${tifLayers.open ? " is-on" : ""}`}
            onClick={tifLayers.onToggle}
            disabled={!homeEnabled && !tifLayers.open}
            title="TIF Layers (Shift+L): the Nebula and the Stars (screened on top) of Stretch's layered TIFF, and Both on top, which edits the two together. Pick one to edit it with the sliders below; the eye shows or hides it"
            aria-label="TIF Layers"
          >
            <Layers size={14} />
            {/* One span: a flex parent with a gap would split "TIF L ayers" (Chris, 7 Dec). */}
            <span className="topbar__tiflayers-name">
              TIF <span className="panel__key">L</span>ayers
            </span>
          </button>
        )}
        <button
          type="button"
          className={gradientTool ? "is-on" : undefined}
          onClick={onGradient}
          disabled={!homeEnabled && !gradientTool}
          title="Masks (M): pick a type (Subject, Depth, Brush, Linear, Radial) to start a layer, then + / − to add or take away shapes on it, and set its sliders below (M or Esc: done)"
          aria-label="Masks"
        >
          <MasksIcon size={14} /> <span className="topbar__label">Masks</span>
        </button>
      </span>
      {presetMenu}
      {autoStyleMenu}
      {/* Plugins, with a gap either side. */}
      {!hidePlugins && <PluginMenu disabled={!homeEnabled} />}
      {/* Astro's 3D Fly-through (ASTRO_ADDS), beside Export: the layered TIFF as a parallax video. */}
      {flyThrough && (
        <button
          type="button"
          className="topbar__flythrough"
          onClick={flyThrough.onOpen}
          disabled={flyThrough.disabled}
          title="3D Fly-through: the picture as Edit shows it, made into a parallax video (landscape for YouTube, portrait for TikTok), saved next to the TIFF"
          aria-label="3D Fly-through"
        >
          <FlyThroughIcon size={14} /> <span>3D Fly-through</span>
        </button>
      )}
      {prepare && (
        <button
          type="button"
          className="topbar__prepare"
          onClick={prepare.onPrepare}
          disabled={prepare.disabled || prepare.busy}
          title="Interpolate"
          aria-label="Prepare"
        >
          <Play size={14} /> <span>{prepare.busy ? "Preparing…" : "Prepare"}</span>
        </button>
      )}
      {/* Export, last: one button, with its name showing. Which photos (selected or all shown), format, size and names are chosen in the dialog it opens. */}
      <button
        type="button"
        className="topbar__export"
        onClick={onExport}
        disabled={!exportEnabled}
        title={
          render
            ? "Render: the frames, with their ramped edits, made into one video"
            : selectedCount > 1
            ? keyLabel(`Export photos: ${selectedCount} are selected (Ctrl-click / Shift-click in the filmstrip or library); choose which in the dialog`)
            : keyLabel("Export photos: the open photo, or all those shown (choose in the dialog). Ctrl-click / Shift-click photos to select several")
        }
        aria-label={render ? "Render" : "Export"}
      >
        <Download size={14} /> <span>{render ? "Render" : "Export"}</span>
      </button>
      </>
      )}
      </div>
    </div>
  );
}


/** The profile menu's hover text on a TIFF, JPEG or FITS. */
const AS_IS_HINT = "As is: this picture is already finished, so no camera profile is applied. Every slider still works on it.";

/** The same menu in astro Edit, where a profile can go on top of a finished picture. */
const AS_IS_PICK_HINT = "As is: the picture as it was saved, with no profile. Pick one to put its contrast and colour on top";
const ON_TOP_HINT = "This profile's contrast and colour, on top of the finished picture. As is takes it off";

/** The menu entry that opens the file dialog rather than choosing a profile. */
const ADD_PROFILE = "__add-profile__";

const squash = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");
const sameCamera = (a: string, b: string) => squash(a) === squash(b);
const coverage = (u: UserProfile) => (u.cameras.length ? `For ${u.cameras.join(", ")}` : "No camera added for it yet");

/** What the menu shows as chosen: a user profile under its own entry. */
function shownProfile(profile: ProfileId, users: UserProfile[]): string {
  const name = userProfileName(profile);
  if (name && users.some((u) => u.name === name)) return userProfileId(name);
  // An Adobe id without the user's profile: it renders as its Shinobi match.
  if (profile === "adobeColor") return "shinobiColour";
  if (profile === "adobeStandard") return "shinobiStandard";
  return profile;
}

function profileHint(profile: ProfileId, users: UserProfile[], camera?: string): string | undefined {
  const name = userProfileName(profile);
  if (!name) return PROFILES.find((p) => p.id === profile)?.hint;
  const u = users.find((x) => x.name === name);
  if (!u) return `${name} isn't in your profiles: Shinobi is used (Add your own profile…)`;
  const covers = !camera || u.cameras.some((c) => sameCamera(c, camera));
  return covers ? `${name}: your profile (${coverage(u)})` : `${name} doesn't cover ${camera}: Shinobi is used for it`;
}
