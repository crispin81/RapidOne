import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { open, save as saveDialog } from "@tauri-apps/plugin-dialog";
import "./App.css";
import "./moduleTweaks.css";
import { ALL_SLIDERS, ASTRO_SLIDERS, BW_OFF, defaultsFor, formatValue, isFinishedPicture, nudge, panelForKey, SLIDER_GROUPS, SUBJECT_SLIDERS, type Adjustments, type SliderDef } from "./adjustments";
import { DEFAULT_PICKS, MIXER_HOLD, holdTarget, tapPick, type PanelPicks } from "./panelKeys";
import {
  adobeColorAvailable,
  exportWorkers,
  flythroughFfmpeg,
  userProfiles as fetchUserProfiles,
  renderDetail,
  addUserProfiles,
  type UserProfile,
  autoTransform,
  developPreview,
  getFullPreview,
  onMemoryLow,
  onPhotoReady,
  onScanProgress,
  readLightroomEdit,
  readLightroomPreset,
  listPresets,
  exportPresets,
  readTextFile,
  savePreset,
  deletePreset,
  prefetchScene,
  setOpenPhoto,
  cachedPreview,
  cameraThumbs,
  prepareSubject,
  maskOverlay,
  maskPin,
  subjectSnapshot,
  findDepth,
  depthAt as depthAtPoint,
  rangeAt as rangeAtPoint,
  objectMask as objectMaskOf,
  partsMask as partsMaskOf,
  peopleOn,
  peopleSubject,
  depthOverlay,
  bokehFocus,
  bokehFocusNearest,
  bokehTint,
  bokehZone,
  sceneInfo as sceneInfoOf,
  lensChoose,
  lensAddProfiles,
  lensPrefs,
  findSubject,
  refreshPhoto,
  cachePreview,
  cachedPreviewKey,
  readSidecar,
  writeSidecar,
  trashPhotos,
  restorePhotos,
  clearHandoffs,
  closeApp,
  moveToUnrated,
  renderPreview,
  renderLayers,
  renderLayersDetail,
  astroTifLayers,
  tifLayerPath,
  isTifLayerPath,
  type TifLayer,
  type LayerRender,
  renderHandoff,
  autoStyleList,
  autoStylePhoto,
  coreCount,
  shotDetails,
  autoStyleLook,
  autoStyleTrain,
  autoStyleExport,
  autoStyleImport,
  onStyleProgress,
  removalAvailable,
  removalModes,
  freeRemoveGpu,
  gpuMemoryLow,
  gpuRemoveTryAnyway,
  setRemovalMode,
  type RemovalMode,
  type RemovalModes,
  removeObject,
  canFindObjects,
  findObjects,
  prepareFind,
  addPhoto,
  removalHold,
  creativeGpuHold,
  removePainted,
  warmDenoise,
  warmLite,
  ratedSubfolder,
  folderViews,
  readFlags,
  prepareNoise,
  type Outline,
  type Removal,
  type Spot,
  type Patch,
  isPatch,
  type AutoStyle,
  type Trashed,
  scanFolder,
  cancelScan,
  setRatingAndPick,
  setLabel,
  engineSettingsFrom,
  defaultProfile,
  type LightroomSettings,
  type ProfileId,
  type RenderSettings,
  pickColour,
  astroStretchPreview,
  astroStretchPresets,
  astroStretchRender,
  astroStretchDetail,
  astroKeepFits,
  astroStackPair,
  astroTypeGuess,
  astroAlignStacks,
  astroCombineRgb,
  astroCombineSho,
  astroSplitHo,
  astroFolderStacks,
  astroStackKind,
  upscalerStatus,
  downloadUpscaler,
  cancelUpscalerDownload,
  upscalePhoto,
  cancelUpscale,
  releaseUpscaler,
  type UpscaleFactor,
  type UpscalerStatus,
} from "./api";
import { sameEdit } from "./sameEdit";
import { applyLightroom, describeApplied, parsePreset, presetWarnings, presetFromLightroom, presetFromPhoto, presetFromState, presetText, type RapidPreset } from "./preset";
import PresetMenu, { type PresetScope } from "./components/PresetMenu";
import ContextMenu, { type ContextMenuItem } from "./components/ContextMenu";
import { AlertTriangle } from "lucide-react";
import { Check, Loader2, Maximize2, RotateCcw, Star, Trash2 } from "lucide-react";
import { LABELS, labelForKey } from "./labels";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import AutoStyleMenu, { type AutoStyleScope } from "./components/AutoStyleMenu";
import DenoiseMenu from "./components/DenoiseMenu";
import SubjectAllButton from "./components/SubjectAllButton";
import LensMenu from "./components/LensMenu";
import PickOverlay, { type PickerKind } from "./components/PickOverlay";
import { checkLensUpdates } from "./lensUpdates";
import { NO_STRIP_FILTER, passesStripFilter, type StripFilter } from "./components/Filmstrip";
import CopyPasteMenu from "./components/CopyPasteMenu";
import RemoveOverlay from "./components/RemoveOverlay";
import PatchOverlay from "./components/PatchOverlay";
// The R1 icon, for Retouch's engine setup screen.
import rapidOneIcon from "../src-tauri/icons/128x128@2x.png";
import { DEFAULT_COPY_GROUPS, pasteSnapshot } from "./copySettings";
import { scopeCloud, scopeInfo } from "./scope/cache";
import { addLight, creativeHold, lightScope, creativePanelForKey, DEFAULT_BOKEH, DEFAULT_CREATIVE, DEFAULT_MIST, DEFAULT_RELIGHT, focusBand, hasCreative, normalizeCreative, removeLight, withBokeh, withLight, withMist, withRelight, type Bokeh, type Creative, type LightKind, type Mist } from "./creative";
import CreativePanels from "./components/CreativePanels";
import type { PanelMode } from "./components/BottomPanel";
import type { ScopePlanes } from "./components/DepthScope";
const DepthScope = lazy(() => import("./components/DepthScope"));
const RelightScope = lazy(() => import("./components/RelightScope"));
import { roundRotate, tiltToVertical } from "./transform";
import BottomPanel from "./components/BottomPanel";
import Filmstrip, { StripFilterBar } from "./components/Filmstrip";
import TitleBar from "./components/TitleBar";
import TopBar from "./components/TopBar";
import { ASTRO_MODES, MODES, type Mode } from "./components/ModeSwitch";
import { HOME_MODES, HomeModeContext, hiddenIn, shownOnlyInAstro, type AstroTab, type EditPart, type HomeMode, type HomeModeState } from "./astroMode";
import StretchPanel from "./components/AstroTab";
import { isRcProblem } from "./components/RcAstro";
import MergeDialog, { mergeProblem, mergeResultOf, type MergeResult, type MergeRow } from "./components/MergeDialog";
import { isTiffPath, lastRcTools, migrateStretchSettings, outsideTiffPaused, STRETCH_CHOICES, STRETCH_FILE_EXTENSIONS, STRETCH_FILE_FILTER, STRETCH_TAKES_OUTSIDE_TIFFS, STRETCH_NEUTRALS, STRETCH_PRESETS, stretchParams, turnImage, turnOf, type ColourType, type NarrowbandSet, type StretchChoices, type StretchPreset, type StretchSettings } from "./stretch";
import StackTab from "./components/StackTab";
import { NEW_STACK, type StackResult, type StackSession } from "./stack";
import { RapidCulling } from "rapidculling/ui";
import { ExportDialog, RapidRetouch } from "rapidretouch/ui";
import TabletLink from "./components/TabletLink";
import { isStreaming, RESUME_AFTER_STREAM, streamState } from "./streamHost";
import Library from "./components/Library";
import { useExport } from "./useExport";
import Viewer, { DragScale } from "./components/Viewer";
import { DEFAULT_CURVES, type Curves } from "./curves";
import { DEFAULT_GRADE, type Grade } from "./grade";
import { DEFAULT_MIXER, type Mixer } from "./mixer";
import { computeHistogram, type Histogram } from "./histogram";
import { isNoCrop, NO_CROP, type Crop } from "./crop";
import { hasDepth, hasSubject, isMaskSlider, mainSubjectIndex, MASK_SLIDER_IDS, maskSliderDef, newGradient, type Gradient, type Stroke } from "./gradients";
import GradientOverlay from "./components/GradientOverlay";
import TifLayersPanel from "./components/TifLayersPanel";
import FlyThroughDialog from "./components/FlyThroughDialog";
import BokehBrushOverlay from "./components/BokehBrushOverlay";
import ViewSwitch, { folderFor, viewOf, type FolderViews } from "./components/ViewSwitch";
import { editFromSnapshot, editHasContent, parseSidecar, PROFILE_ON_FINISHED, sidecarText, snapshotFromEdit, type PhotoLook, type SidecarFile } from "./sidecar";
import { IS_MAC, keyLabel } from "./macKeys";
import { newHistory, recordChange, redo, undo, withEntry, type History, type Snapshot } from "./history";
import type { FullPreview, PhotoInfo, ScanProgress, ViewerImage } from "./types";
import { buildStacks, stackTime } from "./photoStacks";
import { useTimelapse } from "./useTimelapse";
import { RAMP_GROUP, RAMP_KEY, RAMP_SLIDERS } from "./timelapse";
import { timelapseAccess, timelapseAccessTry, timelapseRenderCancel, timelapseRenderFinish, timelapseRenderFrame, timelapseRenderStart, timelapseShortFrames } from "./timelapseApi";
import RenderPanel, { VideoFrameOverlay, type RenderState } from "./components/TimelapseRender";
import TimelapseTimeline, { type TimelineLine } from "./components/TimelapseTimeline";
import { TimelapseSwitch } from "./components/TimelapseSwitch";
import { useClickOff } from "./useClickOff";
import { HOME_BACKDROP } from "./homeBackdrops";
import { loadAstroTunnelImage, saveAstroTunnelImage, type AstroTunnelImage } from "./astroTunnel";

/** The TIF layers' top entry (Chris, 11 Dec): edits the layers as put together. */
const TIF_BOTH = "Both";
/** Whether Both has an edit of its own (the crop is the photo's, not Both's). */
function bothHasEdit(s: Snapshot): boolean {
  return editHasContent(editFromSnapshot({ ...s, crop: undefined }));
}
/** A short key of a text (FNV-1a), for naming Both's picture by the layers' edits. */
function hashText(text: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x01000193;
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    h1 = Math.imul(h1 ^ c, 0x01000193);
    h2 = Math.imul(h2 ^ c, 0x5bd1e995);
  }
  return (h1 >>> 0).toString(36) + (h2 >>> 0).toString(36);
}

/** What a click may land on without closing TIF Layers: the list itself and its button. */
const TIF_PANEL_KEEP = [".tiflayers", '[aria-label="TIF Layers"]'] as const;
/** What a click may land on without closing the Masks tool (see useClickOff in App). */
const MASKS_KEEP = [".gradient-layer", ".panel-dock", '[aria-label="Masks"]', ".pickoverlay", ".topbar__zoomctl"] as const;

const SHOW_NAMES_KEY = "rapidone.showSliderNames";
/** The corridor lines and D65 halo round the photo, on or off (per machine). */
const SURROUND_KEY = "rapidone.d65Surround";

function loadSurround(): boolean {
  try {
    return localStorage.getItem(SURROUND_KEY) !== "false";
  } catch {
    return true;
  }
}
/** The last photo worked on (its path), for the start screen's picture. */
const LAST_PHOTO_KEY = "rapidone.lastPhoto";
/** The last working folder, for "resume last session" on the home screen. */
const LAST_FOLDER_KEY = "rapidone.lastFolder";
/** Timelapse frames whose file is far smaller than the others (timelapse_short_frames): what to do. */
function shortFramesMessage(names: string[]): string {
  const list = names.length > 3 ? `${names.slice(0, 3).join(", ")} and ${names.length - 3} more` : names.join(", ");
  return `${list} ${names.length === 1 ? "is" : "are"} much smaller than the other frames, so ${names.length === 1 ? "it looks" : "they look"} cut short (a bad copy). Copy ${names.length === 1 ? "it" : "them"} again from the card, or take ${names.length === 1 ? "it" : "them"} out of the folder.`;
}
/** Stretch's own last working folder (Chris, 7 Dec): opened again when Stretch starts with none open. */
// Stretch's remembered folder (no longer used: Stretch starts as a clean slate, Chris 10 Dec).
const STRETCH_FOLDER_KEY = "rapidone.astro.stretchFolder";
/** Astro mode remembers its own last folder and photo (Chris, 26 Nov): Resume there goes back to the last
 *  astro folder, a stack's folder or a working folder picked in astro Edit, never a photography shoot. */
const ASTRO_SUFFIX = ".astro";
/** Timelapse remembers its own last folder and frame too (plan, 15 Dec), so photography's are never touched. */
const TIMELAPSE_SUFFIX = ".timelapse";
/** The ending of a mode's own "last folder" and "last photo" keys: photography's have none. */
const suffixOf = (m: HomeMode) => (m === "astro" ? ASTRO_SUFFIX : m === "timelapse" ? TIMELAPSE_SUFFIX : "");
/** Timelapse's home picture (Chris, 16 Dec): the first frame of the last timelapse folder opened. */
const TIMELAPSE_FIRST_FRAME_KEY = "rapidone.timelapse.firstFrame";
/** The home screen's last mode (photography / astro), so the next launch opens in it. */
/** Timelapse's testing access (Chris, 16 Dec): checked on the Rust side, which holds only the code's fingerprint;
 *  entered once on this computer. (Astro's was removed for its release, Chris, 22 Dec.) */
const TIMELAPSE_ACCESS_KEY = "rapidone.timelapse.access";
const HOME_MODE_KEY = "rapidone.homeMode";
const STACK_SESSION_KEY = "rapidone.astro.stackSession";
/** Stretch's "Also keep a 32-bit FITS copy" tick box: "1" ticked. */
/** "Correct lenses automatically" (the Lens button): "1" on. */
const LENS_AUTO_KEY = "rapidone.lensAuto";
/** No removals (a stable value for photos without any). */
const NO_REMOVALS: Spot[] = [];
/** No gradients (a stable value for photos without any). */
const NO_GRADIENTS: Gradient[] = [];
/** The setting groups ticked in Copy settings. */
const COPY_GROUPS_KEY = "rapidone.copyGroups";

/** A photo's file name without its folder or extension. */
const baseName = (path: string) => path.split(/[\\/]/).pop()?.replace(/\.[^.]+$/, "") ?? path;

/** The names toggle is a per-machine preference; storage may be unavailable, so default to on. */
function loadShowNames(): boolean {
  try {
    return localStorage.getItem(SHOW_NAMES_KEY) !== "false";
  } catch {
    return true;
  }
}

function saveShowNames(show: boolean) {
  try {
    localStorage.setItem(SHOW_NAMES_KEY, String(show));
  } catch {
    // Not fatal - the setting just won't be remembered next launch.
  }
}

const SLIDERS_BY_ID = Object.fromEntries(ALL_SLIDERS.map((d) => [d.id, d]));

function byCaptureTime(a: PhotoInfo, b: PhotoInfo): number {
  return a.timestampMs - b.timestampMs || a.fileName.localeCompare(b.fileName);
}

/** How long a notice stays before it goes by itself. */
const NOTICE_MS = 3000;

/** What Before keeps of a photo's edit: its geometry (with the crop), so it fills After's frame. */
const BEFORE_KEEPS = new Set([
  ...(SLIDER_GROUPS.find((g) => g.name === "Keystone")?.sliders.map((d) => d.id) ?? []),
  "autoTransform",
  "lensCorrect",
]);

export default function App() {
  const [folder, setFolder] = useState<string | null>(null);
  // Which mode's memory the open folder was opened under (memorySuffix's value then): no mode shows
  // another's folder or picture on its home screen (Chris, 16 Dec for timelapse; 22 Dec for all three).
  const [folderSuffix, setFolderSuffix] = useState("");
  const openFolderSuffix = useRef<string | null>(null);
  openFolderSuffix.current = folder === null ? null : folderSuffix;
  const [photosByPath, setPhotosByPath] = useState<Record<string, PhotoInfo>>({});
  const [currentPath, setCurrentPath] = useState<string | null>(null);
  const [preview, setPreview] = useState<ViewerImage | null>(null);
  const [cameraPreview, setCameraPreview] = useState<FullPreview | null>(null);
  // Edits live in memory only for now - saving them is a later step.
  // Only the sliders the user has changed, per photo; everything else is the
  // photo's neutral (see `neutrals`).
  const [edits, setEdits] = useState<Record<string, Partial<Adjustments>>>({});
  // Each photo's as-shot white balance in Lightroom's numbers, from the engine.
  const [asShot, setAsShot] = useState<Record<string, { temperature: number; tint: number }>>({});
  const [held, setHeld] = useState<{ sliderId: string; code: string } | null>(null);
  const [curvesByPath, setCurvesByPath] = useState<Record<string, Curves>>({});
  const [gradeByPath, setGradeByPath] = useState<Record<string, Grade>>({});
  const [mixerByPath, setMixerByPath] = useState<Record<string, Mixer>>({});
  // Profile per photo; chosen first, as every slider works on top of it.
  const [profileByPath, setProfileByPath] = useState<Record<string, ProfileId>>({});
  // Crop, straighten and quarter turns per photo (crop.ts); not part of presets.
  const [cropByPath, setCropByPath] = useState<Record<string, Crop>>({});
  // Objects removed per photo (non-destructive patches, removal.rs).
  const [removalsByPath, setRemovalsByPath] = useState<Record<string, Spot[]>>({});
  // Linear and radial gradients per photo (local adjustments, gradient.rs).
  const [gradientsByPath, setGradientsByPath] = useState<Record<string, Gradient[]>>({});
  // The Creative tab's edit per photo (Bokeh now; mist and relight later).
  const [creativeByPath, setCreativeByPath] = useState<Record<string, Creative>>({});
  // The gradient tool is open (which kind new ones are drawn with), or null.
  // The masks are open (the layers panel on the photo).
  const [gradientTool, setGradientTool] = useState(false);
  // With a mask tool open: the picked mask (-1: none), whose numbers the bottom panel's
  // sliders show and set instead of the photo's, and whether it shows in red.
  const [maskPicked, setMaskPicked] = useState(-1);
  const [maskShow, setMaskShow] = useState(true);
  // Clicking off the Masks tool closes it (Chris, 8 Dec), as TIF Layers does: anywhere but the
  // photo's own layer (the masks panel, its bar and pins live there; a click on the grey round the
  // photo, or on the photo with nothing picked, closes it from inside: GradientOverlay's onClose),
  // the sliders below, the Masks button, the pickers and the zoom controls.
  useClickOff(gradientTool, () => setGradientTool(false), MASKS_KEEP);
  // Show mask is ticked whenever the Masks tool opens (Chris, 8 Dec: "always have show mask ticked to
  // begin with"); a new mask ticks it too (below), after a slider move had hidden it.
  useEffect(() => {
    if (gradientTool) setMaskShow(true);
  }, [gradientTool]);
  // A mask's red overlay on the open photo (any kind, combined or not; its subject found once and kept).
  // The open photo's render settings, for the exposure luminosity and colour masks read the photo
  // at (set once viewSettingsFor is: below).
  const keySettingsRef = useRef<(path: string) => RenderSettings | null>(() => null);
  // The picture the mask tools read (Pick, overlay, pins, Object/Parts): the open photo's, or in
  // astro's TIF layers the picked layer's (Both: the layers as put together; Chris 11 Dec).
  const toolPathRef = useRef<(path: string) => string>((path) => path);
  const maskOverlayFor = useCallback(
    (mask: Gradient, long?: number) => (currentPath ? maskOverlay(toolPathRef.current(currentPath), mask, long, keySettingsRef.current(currentPath)) : Promise.resolve(null)),
    [currentPath],
  );
  const maskPinFor = useCallback(
    (mask: Gradient) => (currentPath ? maskPin(toolPathRef.current(currentPath), mask, keySettingsRef.current(currentPath)) : Promise.resolve(null)),
    [currentPath],
  );
  // An Object mask's object, found where it was painted on the open photo.
  const objectMaskFor = useCallback(
    (strokes: Stroke[]) => (currentPath ? objectMaskOf(toolPathRef.current(currentPath), strokes) : Promise.resolve(null)),
    [currentPath],
  );
  // A Parts mask's people parts, found on the open photo.
  const partsMaskFor = useCallback(
    (parts: string[], people?: number[]) => (currentPath ? partsMaskOf(toolPathRef.current(currentPath), parts, people) : Promise.resolve(null)),
    [currentPath],
  );
  // The people on the open photo one by one (their heads), and the subject of just some of them.
  const peopleOnFor = useCallback(() => (currentPath ? peopleOn(toolPathRef.current(currentPath)) : Promise.resolve([])), [currentPath]);
  const peopleSubjectFor = useCallback(
    (people: number[]) => (currentPath ? peopleSubject(toolPathRef.current(currentPath), people) : Promise.resolve(null)),
    [currentPath],
  );
  // The open photo's colour at a point, for a luminosity or colour mask's Pick.
  const rangeAtFor = useCallback(
    (x: number, y: number) => (currentPath ? rangeAtPoint(toolPathRef.current(currentPath), x, y, keySettingsRef.current(currentPath)) : Promise.reject(new Error("no photo"))),
    [currentPath],
  );
  // The open photo's depth, for a depth mask's Show depth picture and its Pick calibration.
  const depthOverlayFor = useCallback(
    (mask: Gradient) => (currentPath ? depthOverlay(toolPathRef.current(currentPath), mask) : Promise.resolve(null)),
    [currentPath],
  );
  const depthAtFor = useCallback(
    (x: number, y: number) => (currentPath ? depthAtPoint(toolPathRef.current(currentPath), x, y) : Promise.reject(new Error("no photo"))),
    [currentPath],
  );
  // The open photo's camera and distance facts (metres), for a depth mask's band labels.
  const sceneInfoFor = useCallback(
    () => (currentPath ? sceneInfoOf(currentPath) : Promise.resolve(null)),
    [currentPath],
  );
  // The Remove tool is open; a removal is running.
  const [removing, setRemoving] = useState(false);
  const [removeBusy, setRemoveBusy] = useState(false);
  // Ctrl+E: Remove with the whole photo selected; bumped to restart the tool that way.
  const [removeWhole, setRemoveWhole] = useState(0);
  // The crop tool is open: the engine renders the photo uncropped under the frame.
  const [cropping, setCropping] = useState(false);
  const [cropAspect, setCropAspect] = useState("Free");
  // The user has added Adobe Color (Lightroom edits asking for it use theirs).
  const [adobeAvailable, setAdobeAvailable] = useState(false);
  // The starting profile for a photo with none chosen: Adobe Color once the user has it, else Shinobi
  // Colour (Chris, 20 Dec 2026). A ref too, for callbacks that build settings when they're called.
  const startProfile = defaultProfile(adobeAvailable);
  const startProfileRef = useRef(startProfile);
  startProfileRef.current = startProfile;
  // Profiles the user added (Documents/RapidOne/Profiles).
  const [userProfilesList, setUserProfilesList] = useState<UserProfile[]>([]);
  const refreshUserProfiles = useCallback(() => {
    fetchUserProfiles()
      .then(setUserProfilesList)
      .catch(() => setUserProfilesList([]));
    adobeColorAvailable()
      .then(setAdobeAvailable)
      .catch(() => setAdobeAvailable(false));
  }, []);
  useEffect(() => refreshUserProfiles(), [refreshUserProfiles]);
  // Profile menu → Add your own profile…: .dcp / .xmp files, copied into their profiles folder.
  const addOwnProfiles = useCallback(async () => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const chosen = await open({ multiple: true, title: "Add your own profile", filters: [{ name: "Profiles", extensions: ["dcp", "DCP", "xmp", "XMP"] }] });
    const paths = chosen ? (Array.isArray(chosen) ? chosen : [chosen]) : [];
    if (!paths.length) return;
    try {
      const [added, skipped] = await addUserProfiles(paths);
      refreshUserProfiles();
      const parts = [];
      if (added.length) parts.push(`Added to your profiles: ${added.join(", ")}.`);
      if (skipped.length) parts.push(`Not added: ${skipped.join("; ")}.`);
      setNotice(parts.join(" ") || null);
    } catch (e) {
      setError(`Couldn't add the profiles: ${e}`);
    }
  }, [refreshUserProfiles]);
  const [histogram, setHistogram] = useState<Histogram | null>(null);
  const [panelVisible, setPanelVisible] = useState(true);
  // The home screen (start prompt) while a folder is open.
  const [home, setHome] = useState(false);
  // Cull | Edit | Retouch, as chosen: Edit at every launch, then whichever was
  // last chosen this session (the mode shown is `mode`, below: Edit's home
  // screen until a folder is open and past it). A module's screen is mounted
  // the first time it's shown and then kept (hidden), so it keeps its place;
  // RapidRetouch's engine only starts once Retouch has been shown.
  const [chosenMode, setMode] = useState<Mode>("edit");
  // Whether a mode was picked this session: astro's empty Edit tab only shows once Edit was chosen;
  // at launch with no folder the app opens on the home menus (Chris, 30 Nov).
  const [modePicked, setModePicked] = useState(false);
  const pickMode = useCallback((m: Mode) => {
    setMode(m);
    setModePicked(true);
  }, []);
  const [visited, setVisited] = useState<Record<Mode, boolean>>({ cull: false, edit: true, retouch: false, stack: false, stretch: false });
  // The home screen's mode row (astro plan, phase 1): it opens in the last mode used,
  // on this machine (Chris, 26 Nov); Photography the first time, or if that mode is hidden now.
  const [homeMode, setHomeModeRaw] = useState<HomeMode>(() => {
    try {
      const saved = localStorage.getItem(HOME_MODE_KEY);
      // Timelapse only once its testing code has been entered on this computer (Chris, 16 Dec).
      if (saved === "timelapse" && localStorage.getItem(TIMELAPSE_ACCESS_KEY) !== "1") return "photography";
      return HOME_MODES.find((m) => m.id === saved && m.ready)?.id ?? "photography";
    } catch {
      return "photography";
    }
  });
  const astro = homeMode === "astro";
  // Timelapse (Chris, 15 Dec): Edit only, with the timeline and the Ramp group; its rules list hides as astro's.
  const timelapse = homeMode === "timelapse";
  // Which last folder / photo to remember and resume: photography's, or astro's or timelapse's own.
  const memorySuffix = useRef("");
  memorySuffix.current = suffixOf(homeMode);
  // Astro mode's rules: the parts of Edit it hides (the list is ASTRO_HIDES in astroMode.tsx).
  const hidden = (part: EditPart) => hiddenIn(homeMode, part);
  // Astro's TIF layers (Chris, 6 Dec; astroMode.tsx ASTRO_ADDS): Stretch's layered TIFF, each layer
  // edited on its own, one at a time. The picked layer's edit is the photo's own (so the bottom panel,
  // undo and the rest work as for any photo); the others' wait under their layer keys (tifLayerPath)
  // and swap in when picked. Photography never lists layers, so none of this runs there.
  const [tifLayersByPath, setTifLayersByPath] = useState<Record<string, TifLayer[] | null>>({});
  const [tifPanel, setTifPanel] = useState(false);
  const [tifLayerSel, setTifLayerSel] = useState<Record<string, string>>({});
  const [tifLayerHidden, setTifLayerHidden] = useState<Record<string, string[]>>({});
  const tifLayers = shownOnlyInAstro(homeMode, "tifLayers") && currentPath ? (tifLayersByPath[currentPath] ?? null) : null;
  const tifSelected = currentPath && tifLayers ? (tifLayerSel[currentPath] ?? tifLayers[0].name) : null;
  // The Both entry on top of the list (Chris, 11 Dec): an edit of the layers as put together. Its
  // edit waits under its layer key like the others' and swaps in when picked.
  useEffect(() => {
    if (!shownOnlyInAstro(homeMode, "tifLayers") || !currentPath || !/\.tiff?$/i.test(currentPath) || currentPath in tifLayersByPath) return;
    const path = currentPath;
    void astroTifLayers(path)
      .catch(() => null)
      .then((l) => setTifLayersByPath((prev) => ({ ...prev, [path]: l && l.length ? l : null })));
  }, [homeMode, currentPath, tifLayersByPath]);
  useEffect(() => {
    if (!tifLayers) setTifPanel(false);
  }, [tifLayers]);
  // Clicking anywhere off the TIF Layers panel closes it (Chris, 7 Dec), as a pop-up would; the picked
  // layer stays picked. The same shared behaviour as the Masks panel (useClickOff).
  useClickOff(tifPanel, () => setTifPanel(false), TIF_PANEL_KEEP);
  // The Hubble palette reaches everything, menus and dialogs outside the app's root included:
  // the --c-* colours are swapped on <html> (Edit included, Chris 26 Nov).
  useLayoutEffect(() => {
    document.documentElement.classList.toggle("astro", astro);
  }, [astro]);
  // Stretch's settings, kept here so they outlast a switch to another tab (framework: no image yet).
  const [stretch, setStretch] = useState<StretchSettings>(STRETCH_NEUTRALS);
  // Stretch always starts on Normal (Chris, 12 Dec: "make Normal the default ... whatever is closest to preview"):
  // the sliders start at 0, and 0 on Mids is Normal's brightness whatever preset is lit, so a remembered Light or
  // Strongest was lit over a picture that looked like Normal. A stack's own saved preset still comes back from
  // its sidecar, with its own sliders.
  const [stretchPreset, setStretchPreset] = useState<StretchPreset>("linked");
  const [stretchPreviewOn, setStretchPreviewOn] = useState(true);
  const [stretchChoices, setStretchChoices] = useState<StretchChoices>(STRETCH_CHOICES);
  const [stretchHistogram, setStretchHistogram] = useState<number[] | null>(null);
  const [stretchBusy, setStretchBusy] = useState(false);
  // A Stretch slider's key is held: the viewer leaves the wheel to it, as Edit's does.
  const [stretchHeld, setStretchHeld] = useState(false);
  const [stretchRendering, setStretchRendering] = useState(false);
  // Pictures Stretch has rendered (its 16-bit TIFF → the 32-bit FITS kept, or null), remembered: going
  // back to Stretch from one asks first (Chris, 1 Dec).
  const [rendered, setRenderedRaw] = useState<Record<string, string | null>>(() => {
    try {
      return JSON.parse(localStorage.getItem("rapidone.astro.rendered") ?? "{}") ?? {};
    } catch {
      return {};
    }
  });
  const markRendered = useCallback((tif: string, fits: string | null) => {
    setRenderedRaw((m) => {
      const next = { ...m, [tif]: fits };
      try {
        localStorage.setItem("rapidone.astro.rendered", JSON.stringify(next));
      } catch {
        // No storage: it asks only this session.
      }
      return next;
    });
  }, []);
  // How far each rendered TIFF was turned by Stretch's rotate buttons (quarter turns; not listed: none), so
  // Before lines up when stretching it again from its FITS, which is never turned.
  const [renderedTurns, setRenderedTurns] = useState<Record<string, number>>(() => {
    try {
      return JSON.parse(localStorage.getItem("rapidone.astro.renderedTurns") ?? "{}") ?? {};
    } catch {
      return {};
    }
  });
  const markRenderedTurn = useCallback((tif: string, quarter: number) => {
    if (!quarter) return;
    setRenderedTurns((m) => {
      const next = { ...m, [tif]: quarter };
      try {
        localStorage.setItem("rapidone.astro.renderedTurns", JSON.stringify(next));
      } catch {
        // No storage: only this session.
      }
      return next;
    });
  }, []);
  // Stretch working from a kept FITS rather than the picture selected (its rendered TIFF).
  const [stretchSource, setStretchSource] = useState<string | null>(null);
  // A stack to open in Stretch with every setting reset (set when going back from Edit).
  const stretchFresh = useRef<string | null>(null);
  // The question asked on the way back to Stretch from a rendered picture.
  const [stretchReturn, setStretchReturn] = useState<{ tif: string; fits: string | null } | null>(null);
  // The question asked on the way from Stretch to Stack (a new stack): the picture being stretched.
  const [stackAsk, setStackAsk] = useState<string | null>(null);
  const [stretchView, setStretchView] = useState<{ path: string; url: string; width: number; height: number; quarter: number } | null>(null);
  // The 32-bit FITS copy is always kept on the move to Edit now (Chris, 1 Dec): no tick box.
  // Stack's session: what was shot, the frames added, the settings (nothing stacked yet).
  // Stack's choices and folders (Deep space / Landscape, Manual / Smart scope, the setup, the folders
  // added, combine and sliders) are remembered on this machine (Chris, 30 Nov).
  const [stackSession, setStackSessionRaw] = useState<StackSession>(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(STACK_SESSION_KEY) ?? "null");
      return saved && typeof saved === "object" ? { ...NEW_STACK, ...saved, settings: { ...NEW_STACK.settings, ...(saved.settings ?? {}) } } : NEW_STACK;
    } catch {
      return NEW_STACK;
    }
  });
  const setStackSession = useCallback((s: StackSession) => {
    setStackSessionRaw(s);
    try {
      localStorage.setItem(STACK_SESSION_KEY, JSON.stringify(s));
    } catch {
      // No storage: it starts fresh next time.
    }
  }, []);
  // The last finished stack (seiza): handed to Stretch, which shows it until its engine exists.
  const [stackResult, setStackResult] = useState<StackResult | null>(null);
  // The top bar's places for Retouch's toolbar (so every tab shares one bar).
  const [retouchLeft, setRetouchLeft] = useState<HTMLDivElement | null>(null);
  const [retouchStatus, setRetouchStatus] = useState<HTMLDivElement | null>(null);
  const [retouchRight, setRetouchRight] = useState<HTMLDivElement | null>(null);
  // The slider panel docks over the bottom of the viewer (the corridor runs on
  // under its see-through bar); the viewer keeps the photo above it.
  const dockRef = useRef<HTMLDivElement | null>(null);
  const [dockHeight, setDockHeight] = useState(0);
  useLayoutEffect(() => {
    const el = dockRef.current;
    // None (another tab): the last height stands, as coming back starts from it. Only read with the panel up.
    if (!el) return;
    // Before the first paint too: the viewer keeps the photo above it, so a late height moved the frame.
    setDockHeight(el.offsetHeight);
    const ro = new ResizeObserver(() => setDockHeight(el.offsetHeight));
    ro.observe(el);
    return () => ro.disconnect();
  });
  // The D65 corridor lines and halo round the photo (top bar tick box).
  const [surround, setSurround] = useState(loadSurround);
  const toggleSurround = useCallback(() => {
    setSurround((prev) => {
      try {
        localStorage.setItem(SURROUND_KEY, String(!prev));
      } catch {
        // Not fatal: just not remembered next launch.
      }
      return !prev;
    });
  }, []);
  // Full frame (F): the photo fills the viewer, out of the corridor.
  const [fullFrame, setFullFrame] = useState(false);
  // A pointer is down on the slider panel (dragging a slider, curve, wheel):
  // the photo's hover holds still meanwhile.
  const [adjusting, setAdjusting] = useState(false);
  // Which panel group it's in (the Keystone group shows the alignment grid over the photo).
  const [adjustingGroup, setAdjustingGroup] = useState<string | null>(null);
  useEffect(() => {
    const down = (e: PointerEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest?.(".panel")) {
        setAdjusting(true);
        setAdjustingGroup(target.closest<HTMLElement>("[data-group]")?.dataset.group ?? null);
      }
    };
    const up = () => {
      setAdjusting(false);
      setAdjustingGroup(null);
    };
    window.addEventListener("pointerdown", down);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
    return () => {
      window.removeEventListener("pointerdown", down);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
    };
  }, []);
  // The panel selected by its letter key (lit up); slider letters then work within it.
  const [selectedPanel, setSelectedPanel] = useState<string | null>(null);
  // The Creative panel selected: its own, so a RAW panel left selected doesn't dim Creative's.
  const [creativePanel, setCreativePanel] = useState<string | null>(null);
  // Its sliders' held letters go to CreativePanels, which knows them; and a fresh scope on Depth's reset.
  const creativeAdjust = useRef<((id: string, steps: number, coarse: boolean, reset: boolean) => void) | null>(null);
  const [scopeKey, setScopeKey] = useState(0);
  // What's picked inside the Mixer, Grade, Fine tuning and Curves panels.
  const [picks, setPicks] = useState<PanelPicks>(DEFAULT_PICKS);
  const onPicks = useCallback((p: Partial<PanelPicks>) => setPicks((prev) => ({ ...prev, ...p })), []);
  // RAW or Creative at the bottom panel's far left: a UI state, remembered this session (not part
  // of the edit). A mask tool open always shows RAW, since its sliders are the masks'.
  const [panelMode, setPanelModeState] = useState<PanelMode>(() => {
    try {
      return localStorage.getItem("rapidone.panelMode") === "creative" ? "creative" : "raw";
    } catch {
      return "raw";
    }
  });
  const changePanelMode = useCallback((m: PanelMode) => {
    setPanelModeState(m);
    try {
      localStorage.setItem("rapidone.panelMode", m);
    } catch {
      // Not fatal: the choice is forgotten next launch.
    }
  }, []);
  // The Depth Scope and its focus bands in Creative.
  const [creativeScopeDocked, setCreativeScopeDocked] = useState(true);
  // The Relight space's own dock: in the Relight panel, or floating over the photo.
  const [relightScopeDocked, setRelightScopeDocked] = useState(true);
  const [creativeShowDepth, setCreativeShowDepth] = useState(false);
  const [creativeDepthImage, setCreativeDepthImage] = useState<string | null>(null);
  // The focus-plane tint while a Depth Scope plane is dragged (the focus yellow, the rest
  // dimmed), cleared shortly after the drag stops.
  const [creativeTint, setCreativeTint] = useState(false);
  const [creativeTintImage, setCreativeTintImage] = useState<string | null>(null);
  const tintTimer = useRef<number | null>(null);
  const beginTint = useCallback(() => {
    setCreativeTint(true);
    if (tintTimer.current !== null) window.clearTimeout(tintTimer.current);
    tintTimer.current = window.setTimeout(() => setCreativeTint(false), 500);
  }, []);
  // The start screen's picture: the last photo worked on, from its folder's
  // cache; undefined (the Isle of Skye default) if there's none or it's gone.
  // Timelapse's is its own (Chris, 16 Dec): the first frame of the last timelapse folder, never
  // photography's photo; the default picture until a timelapse folder has been opened.
  const [startImage, setStartImage] = useState<string | undefined>();
  // Looked up again at each change of mode, so photography's is the last photo open there this session,
  // not the one from before the app started (Chris, 22 Dec). Astro doesn't use it (astroTunnel, below).
  useEffect(() => {
    let last: string | null = null;
    try {
      last = localStorage.getItem(homeMode === "timelapse" ? TIMELAPSE_FIRST_FRAME_KEY : LAST_PHOTO_KEY);
    } catch {
      // No storage: keep the default picture.
    }
    setStartImage(undefined);
    if (!last) return;
    let live = true;
    cachedPreview(last)
      .then((c) => live && c && setStartImage(c.preview.imageBase64))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [homeMode]);
  // Resume last session (the home screen's second choice on a fresh start): the
  // folder and photo of last time, opened again.
  // Kept up to date as folders are opened (each mode its own), so a mode switched to later in the session
  // offers its own folder, not the one it had at start-up.
  const [lastFolders, setLastFolders] = useState<{ photography: string | null; astro: string | null; timelapse: string | null }>(() => {
    try {
      return {
        photography: localStorage.getItem(LAST_FOLDER_KEY),
        astro: localStorage.getItem(LAST_FOLDER_KEY + ASTRO_SUFFIX),
        timelapse: localStorage.getItem(LAST_FOLDER_KEY + TIMELAPSE_SUFFIX),
      };
    } catch {
      return { photography: null, astro: null, timelapse: null };
    }
  });
  const [resumePhoto, setResumePhoto] = useState<string | null>(null);
  const [showNames, setShowNames] = useState(loadShowNames);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Information (not a problem): e.g. what a Lightroom preset applied and skipped.
  const [notice, setNotice] = useState<string | null>(null);
  // Undo after a delete: its own bar (a notice could be replaced at once, e.g. by the next photo's
  // Lightroom edit being read, taking the button with it), up for a while whatever else is said.
  const [undoDelete, setUndoDelete] = useState<{ text: string; items: Trashed[] } | null>(null);
  useEffect(() => {
    if (!undoDelete) return;
    const t = window.setTimeout(() => setUndoDelete(null), 4 * NOTICE_MS);
    return () => window.clearTimeout(t);
  }, [undoDelete]);
  // Lens profiles: checked for an update once a week, a little after starting (quietly
  // unless one came).
  useEffect(() => {
    const t = window.setTimeout(() => {
      void checkLensUpdates().then((m) => m && setNotice(m));
    }, 20000);
    return () => window.clearTimeout(t);
  }, []);
  // A notice goes by itself after a few seconds (a new one starts the time again); errors stay until dismissed.
  useEffect(() => {
    if (!notice) return;
    const t = window.setTimeout(() => setNotice(null), NOTICE_MS);
    return () => window.clearTimeout(t);
  }, [notice]);

  // Stacks, as in Lightroom: a photo and the TIFFs Retouch handed back
  // (`<name>_retouched.tif`, `_retouched-2.tif` ...) form one stack, the newest
  // TIFF on top. A collapsed stack shows only its top; the badge opens it.
  const [expandedStacks, setExpandedStacks] = useState<ReadonlySet<string>>(new Set());
  const stackByMember = useMemo(() => buildStacks(Object.values(photosByPath)), [photosByPath]);
  const sortedPhotos = useMemo(() => {
    // A handed-back TIFF has no capture time of its own: it sits where its photo does.
    const all = Object.values(photosByPath).map((p) => {
      const timestampMs = stackTime(p, stackByMember, photosByPath);
      return timestampMs === p.timestampMs ? p : { ...p, timestampMs };
    });
    return all.sort(byCaptureTime);
  }, [photosByPath, stackByMember]);
  const allPhotos = useMemo(() => {
    const out: PhotoInfo[] = [];
    const done = new Set<string>();
    const byPath = new Map(sortedPhotos.map((x) => [x.path, x]));
    for (const p of sortedPhotos) {
      const st = stackByMember.get(p.path);
      if (!st) {
        out.push(p);
        continue;
      }
      if (done.has(st.parent)) continue;
      done.add(st.parent);
      // Open when asked, or while the photo being edited is one of the hidden members.
      const open = expandedStacks.has(st.parent) || Boolean(currentPath && currentPath !== st.top && st.members.includes(currentPath));
      const members = open ? [...st.members].reverse() : [st.top];
      for (const m of members) {
        const photo = byPath.get(m);
        if (photo) out.push(photo);
      }
    }
    return out;
  }, [sortedPhotos, stackByMember, expandedStacks, currentPath]);
  /** For the badge on a stack's first shown photo: how many it holds, and whether it is open. */
  const stackBadges = useMemo(() => {
    const badges: Record<string, { count: number; open: boolean }> = {};
    const shown = new Set(allPhotos.map((p) => p.path));
    const seen = new Set<string>();
    for (const p of allPhotos) {
      const st = stackByMember.get(p.path);
      if (!st || seen.has(st.parent)) continue;
      seen.add(st.parent);
      badges[p.path] = { count: st.members.length, open: st.members.filter((m) => shown.has(m)).length > 1 };
    }
    return badges;
  }, [allPhotos, stackByMember]);
  const toggleStack = useCallback(
    (path: string) => {
      const parent = stackByMember.get(path)?.parent;
      if (!parent) return;
      setExpandedStacks((prev) => {
        const next = new Set(prev);
        if (!next.delete(parent)) next.add(parent);
        return next;
      });
    },
    [stackByMember],
  );
  // The filmstrip's filter (exact stars, picked): what's shown, stepped
  // through with the arrows, and what "All photos" actions apply to.
  const [stripFilter, setStripFilter] = useState<StripFilter>(NO_STRIP_FILTER);
  // Stretch shows stacks only: FITS and nothing else (Chris, 9 Dec: "tifs should not show in stretch";
  // 10 Dec: "make sure it only recognises fits", after a render folder's JPEG was picked up). A render is
  // stretched already, and GraXpert can't read our layered TIFF; Stretch goes back to its FITS (stack_of).
  const stretchOnlyStacks = chosenMode === "stretch";

  const isStretchablePath = (p: string) => /\.(fit|fits|fts|tif|tiff)$/i.test(p);
  // Stretch has a working file, not a working folder (Chris, 10 Dec): the strip shows the one FITS open.
  // (Only Stretch follows the open photo here, so Edit's list doesn't change on every step.)
  const stretchFile = stretchOnlyStacks ? currentPath : null;
  const photos = useMemo(
    () => allPhotos.filter((p) => passesStripFilter(p, stripFilter) && !(stretchOnlyStacks && !(isStretchablePath(p.path) && p.path === stretchFile))),
    [allPhotos, stripFilter, stretchOnlyStacks, stretchFile],
  );
  const currentIndex = currentPath ? photos.findIndex((p) => p.path === currentPath) : -1;
  // A filter that hides the current photo moves to the first one shown.
  useEffect(() => {
    if (currentPath && currentIndex === -1 && photos.length > 0 && photosByPath[currentPath]) setCurrentPath(photos[0].path);
    // Only when the filter (or the list) changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stripFilter, photos.length]);
  // Photos per star, picked and per colour label, for the filter's buttons.
  const stripCounts = useMemo(() => {
    const stars = [0, 0, 0, 0, 0];
    let picked = 0;
    const labels: Record<string, number> = {};
    for (const p of allPhotos) {
      if (p.rating >= 1 && p.rating <= 5) stars[p.rating - 1]++;
      if (p.pick) picked++;
      if (p.label) labels[p.label] = (labels[p.label] ?? 0) + 1;
    }
    return { stars, picked, labels };
  }, [allPhotos]);
  // The photo being edited stays open even when the filter hides it (a filter that matches nothing,
  // or for the moment before the effect above moves to the first one shown). Before this, a hidden
  // photo counted as "no photo", which sent Edit (and Retouch) back to the home screen.
  const currentPhoto = currentIndex >= 0 ? photos[currentIndex] : ((currentPath && (allPhotos.find((p) => p.path === currentPath) ?? photosByPath[currentPath])) || null);
  // Stretch → Edit: what the viewer keeps showing while the rendered TIFF's folder opens (see stretchToEdit).
  const [handover, setHandover] = useState<{ photo: typeof currentPhoto; preview: ViewerImage | null; until: string } | null>(null);
  // Photos picked for export (Ctrl-click toggles, Shift-click takes a range) in
  // the filmstrip or the library; empty means just the open photo.
  const [selection, setSelection] = useState<ReadonlySet<string>>(new Set());
  const selectionAnchor = useRef<string | null>(null);
  // The photo on screen is where a Shift-click range starts from, however it got there (clicked,
  // stepped to with the keys, resumed); a Ctrl-click moves the start without changing photo.
  useEffect(() => {
    if (currentPath) selectionAnchor.current = currentPath;
  }, [currentPath]);
  // The main pane: the loupe (one photo, with the filmstrip) or the library (a grid).
  const [libraryView, setLibraryView] = useState(false);
  // Stretch has no library (one working file): it always shows the loupe.
  useEffect(() => {
    if (chosenMode === "stretch" && libraryView) setLibraryView(false);
  }, [chosenMode, libraryView]);
  const [libraryZoom, setLibraryZoom] = useState(170);
  // The home screen (also the opening screen) has no Cull | Edit | Retouch:
  // nothing to switch to until a folder is open and you're past it.
  // (In Cull, a folder being opened has no photo picked in Edit yet: Cull stays on screen meanwhile.)
  // Cull, Stack and Stretch work without a photo open; Edit and Retouch need one.
  // Astro's Edit is the Edit tab even with no photo open yet (Chris, 26 Nov): its bars and panel
  // show, and the viewer offers to open a folder. Photography's Edit with no photo is the home screen.
  const astroEmptyEdit = homeMode === "astro" && chosenMode === "edit" && modePicked && !home && !currentPhoto;
  // Astro mode always opens on its home screen, even with a folder open or one to resume, until a tab
  // is picked there; Photography keeps its own behaviour (Chris, 30 Nov).
  const atHome = home || (homeMode === "astro" && !modePicked) || (!currentPhoto && chosenMode !== "cull" && chosenMode !== "stack" && chosenMode !== "stretch" && !astroEmptyEdit);
  const mode: Mode = atHome ? "edit" : chosenMode;
  // RULE (Chris, 16 Dec): every home-screen layout (the tunnel with its terminal prompt: the home screens, astro's
  // empty Edit, Stretch with no picture) shows no filmstrip down the side and no slider panel along the bottom.
  // It's the Viewer's own test (no photo, or home), with the Stretch → Edit handover's picture counting as a photo.
  const shownPhoto = handover?.photo ?? currentPhoto;
  const homeLayout = atHome || ((mode === "edit" || mode === "stretch") && !shownPhoto);
  // A cancel (file / folder picker, or a dialog's cancel) that would leave astro's Edit or Stretch empty goes back to
  // the astro home menu instead (Chris, 16 Dec). Read at the time of the cancel, after the picker's wait.
  const emptyNow = useRef({ homeMode, mode, shownPhoto });
  emptyNow.current = { homeMode, mode, shownPhoto };
  const backHomeIfEmpty = useCallback(() => {
    const n = emptyNow.current;
    if (n.homeMode === "astro" && (n.mode === "edit" || n.mode === "stretch") && !n.shownPhoto) setModePicked(false);
  }, []);
  // Astro's tunnel picture (Chris, 11 Dec): the last picture astro's Edit showed, its own (never
  // photography's), and only Edit's: Stack and Stretch leave it as it is. Edit's settled engine
  // render of the open photo (not a half-size one while a slider moves, nor a stand-in), kept for the
  // next start a moment after it settles (astroTunnel.ts).
  const [astroTunnel, setAstroTunnel] = useState<AstroTunnelImage | null>(null);
  useEffect(() => {
    void loadAstroTunnelImage().then((kept) => kept && setAstroTunnel((now) => now ?? kept));
  }, []);
  const astroTunnelTimer = useRef<number | null>(null);
  useEffect(() => {
    if (!astro || mode !== "edit" || atHome || !currentPath || !preview) return;
    if (preview.path !== currentPath || preview.source !== "engine" || preview.pending || preview.interactive) return;
    if (!preview.imageBase64.startsWith("data:image/")) return;
    const shot = { path: currentPath, src: preview.imageBase64 };
    setAstroTunnel(shot);
    // Not cancelled by leaving Edit: the last picture is the one to keep.
    if (astroTunnelTimer.current !== null) window.clearTimeout(astroTunnelTimer.current);
    astroTunnelTimer.current = window.setTimeout(() => {
      astroTunnelTimer.current = null;
      void saveAstroTunnelImage(shot);
    }, 1000);
  }, [astro, mode, atHome, currentPath, preview]);
  // Stretch shows Edit's library, filmstrip and viewer (Chris, 1 Dec), with its own panel.
  const editLayout = mode === "edit" || mode === "stretch";
  // The stack Stretch has open was shot through a dual-band filter (its HOO default, for Reset all adjustments).
  const [stretchDualBand, setStretchDualBand] = useState<{ for: string; dual: boolean; sho?: boolean; seestar?: boolean; so?: boolean; broadband?: boolean } | null>(null);
  // A colour stack whose header doesn't say how it was shot (Chris, 15 Dec: "so it only shows the default if it's
  // certain, otherwise a question"): HO when its stars say so for certain (`astro_type_guess`), else asked.
  const [stretchGuess, setStretchGuess] = useState<{ for: string; pick: "ho" | "broadband" | null; reason: string } | null>(null);
  const [typeAsk, setTypeAsk] = useState<{ path: string; reason: string } | null>(null);
  const typeAnswered = useRef(new Set<string>());
  // What Stretch works on: the kept FITS when stretching a rendered picture again, else the one selected,
  // and only if it's a FITS (Chris, 10 Dec): a JPEG or TIFF selected leaves Stretch empty.
  // Working file (Chris, 10 Dec): a FITS, or a 16 / 32-bit TIFF opened by hand (its type asked for).
  const stretchPath = stretchSource ?? (currentPath && isStretchablePath(currentPath) ? currentPath : null);
  const haFound = useMemo(() => {
    if (mode !== "stretch" || !stretchPath) return null;
    // Partners aren't added on their own any more (Chris, 10 Dec): Combine (Import and merge) comes up with them
    // filled in when the stack is opened, and the Ha picked there is `haPath`.
    return null;
  }, [mode, stretchPath]);
  useEffect(() => {
    const here = stretchPath;
    if (mode !== "stretch" || !here) return;
    let live = true;
    astroStackPair(here)
      .then(async (p) => {
        if (!live) return;
        // A dual-band stack (its FITS FILTER: a Seestar's LP, a Dwarf's HO …) opens as HO (`colourTypeOf`).
        setStretchDualBand({ for: here, dual: p.dualBand, sho: Boolean(p.sho), seestar: Boolean(p.seestar), so: Boolean(p.soOnly), broadband: Boolean(p.broadband) });
        // An SO (SII + OIII) stack alone (Chris, 15 Dec): no colour type is what it is, so Colour stays off.
        if (p.soOnly) setNotice(`${here.split(/[\\/]/).pop()} is an SII + OIII (SO) stack: on its own it has no colour type here. Import and merge it with its HO stack for SHO.`);
        // Broadband for certain (Chris, 17 Dec): nothing to guess or ask.
        if (p.dualBand || p.sho || p.soOnly || p.broadband) return;
        // No filter in the file: its stars, picked only when certain, else asked (once per file, unless a type was
        // already picked for it).
        const g = await astroTypeGuess(here).catch(() => null);
        if (!live || !g) return;
        const name = here.split(/[\\/]/).pop();
        setStretchGuess({ for: here, pick: g.pick, reason: g.reason });
        if (g.pick) setNotice(`${name} has no filter in the file: ${g.pick === "ho" ? "HO" : "Broadband"}, picked from the stars' colours (${g.reason})`);
        else if (!typeAnswered.current.has(here)) {
          // A type already picked for this stack (its Stretch settings beside it) isn't asked again.
          const saved = await readSidecar(`${here}.stretch`).catch(() => null);
          let picked = false;
          try {
            picked = Boolean(saved && JSON.parse(saved)?.choices?.colourType);
          } catch {
            picked = false;
          }
          if (live && !picked) setTypeAsk({ path: here, reason: g.reason });
        }
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [mode, stretchPath]);
  // HO from the header, or (no filter in the file) from its stars when they say so for certain.
  const dualBandHere = Boolean(stretchPath && ((stretchDualBand?.for === stretchPath && stretchDualBand.dual) || (stretchGuess?.for === stretchPath && stretchGuess.pick === "ho")));
  // A Dwarf SHO file (HO and SO images in one FITS): opens as SHO.
  const shoFileHere = Boolean(stretchPath && stretchDualBand?.for === stretchPath && stretchDualBand.sho);
  // A Seestar's stack: HOO / Hubble's +30% colour (Chris, 10 Dec).
  const seestarHere = Boolean(stretchPath && stretchDualBand?.for === stretchPath && stretchDualBand.seestar);
  // An SO stack alone: no colour type offered (Colour off), until it's merged with its HO stack.
  const soOnlyHere = Boolean(stretchPath && stretchDualBand?.for === stretchPath && stretchDualBand.so);
  // What the renders get: Colour off for an SO stack alone (the choices themselves left as they are).
  // Broadband for certain (`broadband_filter`: UV/IR-cut or Dwarf Astro FILTER, Combine's RGB / LRGB, picked as
  // broadband in Stack): Broadband only (Chris, 17 Dec), whatever type was saved for it.
  const broadbandHere = Boolean(stretchPath && stretchDualBand?.for === stretchPath && stretchDualBand.broadband);
  // Without the rotate buttons' turn: a turn mustn't ask the engine for anything (it's put on what's shown, below).
  const choicesKey = JSON.stringify({ ...stretchChoices, quarter: undefined });
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const stretchLook = useMemo<StretchChoices>(() => ({ ...stretchChoices, quarter: undefined }), [choicesKey]);
  const turnRef = useRef(0);
  turnRef.current = turnOf(stretchChoices.quarter);
  const stretchChoicesHere = useMemo(
    () => (soOnlyHere ? { ...stretchLook, colourOff: true } : broadbandHere && stretchLook.colourType && stretchLook.colourType !== "broadband" ? { ...stretchLook, colourType: "broadband" as const } : stretchLook),
    [soOnlyHere, broadbandHere, stretchLook],
  );
  // Add lines (Chris, 9 Dec): OIII and SII stacks beside the colour one, without a full Ha + OIII set.
  const linesFound = useMemo(() => {
    const here = stretchPath;
    if (mode !== "stretch" || !here) return null;
    return null as { oiii: string | null; sii: string | null } | null;
  }, [mode, stretchPath]);
  // Mono narrowband (Chris, 8 Dec): the Ha, OIII and SII stacks Combine puts together. Brought in by hand
  // (Import and merge: kept in the stack's Stretch settings), or the set a Stack run saved beside the stack.
  const [nbMerged, setNbMerged] = useState<{ for: string; set: NarrowbandSet } | null>(null);
  const nbSet = useMemo<NarrowbandSet | null>(() => {
    if (mode !== "stretch" || !stretchPath) return null;
    if (nbMerged && nbMerged.for === stretchPath) return nbMerged.set;
    const kept = stretchChoices.nbFiles;
    if (kept && kept.ha === stretchPath) return kept;
    return null;
  }, [mode, stretchPath, nbMerged, stretchChoices.nbFiles]);
  // Stretch's settings kept beside the stack (Chris, 8 Dec: they were only in memory, lost on a restart):
  // `sidecars/<stack>.stretch.rpd`, its own file so Edit's `.rpd` of the same file is never touched.
  // Read when Stretch opens a stack, written a moment after any change.
  const stretchLoaded = useRef<string | null>(null);
  useEffect(() => {
    if (mode !== "stretch" || !stretchPath || stretchLoaded.current === stretchPath) return;
    const path = stretchPath;
    let live = true;
    void readSidecar(`${path}.stretch`)
      .catch(() => null)
      .then((text) => {
        if (!live) return;
        try {
          const f = text ? JSON.parse(text) : null;
          if (stretchFresh.current === path) {
            // Back from Edit: a fresh start, as Reset all adjustments; the colour mode (Broadband or dual-band) kept.
            stretchFresh.current = null;
            setStretch({ ...STRETCH_NEUTRALS });
            setStretchChoices((c) => ({ ...STRETCH_CHOICES, ...lastRcTools(), palette: c.palette === "natural" ? "natural" : "hubble", colourOff: c.colourOff }));
            setStretchPreset("linked");
          } else if (f && f.format === "rapidone-stretch") {
            if (f.settings) setStretch({ ...STRETCH_NEUTRALS, ...migrateStretchSettings(f.settings) });
            if (f.choices) setStretchChoices({ ...STRETCH_CHOICES, ...f.choices });
            if (f.preset && STRETCH_PRESETS.some((x) => x.id === f.preset)) setStretchPreset(f.preset);
            // Unlinked and Keep colours are gone (Chris, 9 Dec): a stack saved on either opens on Normal.
            else if (f.preset === "unlinked" || f.preset === "colours") setStretchPreset("linked");
          }
          // Never opened in Stretch before: the way up it was shot, not the last stack's turn, and the RC buttons as last pressed.
          // (Nothing to change: the same choices, so opening a stack doesn't write it a settings file.)
          if (!f) {
            const rc = lastRcTools();
            const same = (c: StretchChoices) => !c.quarter && !c.rcNoise === !rc.rcNoise && !c.rcStars === !rc.rcStars && !c.rcDeblur === !rc.rcDeblur;
            setStretchChoices((c) => (same(c) ? c : { ...c, ...rc, quarter: 0 }));
          }
        } catch {
          // An unreadable file: Stretch starts as it is.
        }
        stretchLoaded.current = path;
      });
    return () => {
      live = false;
    };
  }, [mode, stretchPath, setStretchPreset]);
  // A set brought in by Import and merge goes into the stack's Stretch settings once they're read (so it comes
  // back when the Ha stack is opened again).
  useEffect(() => {
    if (!nbMerged || nbMerged.for !== stretchPath || stretchLoaded.current !== stretchPath) return;
    if (JSON.stringify(stretchChoices.nbFiles ?? null) !== JSON.stringify(nbMerged.set)) setStretchChoices((c) => ({ ...c, nbFiles: nbMerged.set }));
  });
  useEffect(() => {
    if (mode !== "stretch" || !stretchPath || stretchLoaded.current !== stretchPath) return;
    const path = stretchPath;
    const t = window.setTimeout(() => {
      const text = JSON.stringify({ format: "rapidone-stretch", version: 1, updated: new Date().toISOString(), preset: stretchPreset, settings: stretch, choices: stretchChoices }, null, 2) + "\n";
      writeSidecar(`${path}.stretch`, text).catch(() => undefined);
    }, 600);
    return () => window.clearTimeout(t);
  }, [mode, stretchPath, stretch, stretchChoices, stretchPreset]);
  // The stretch preview of the photo on screen, made on the Rust side (cut to 1600 px, cached per file).
  // HOO is made once per stack and its earlier steps (StarNet runs for it): until then the preview shows a
  // quick HOO first, then the full one (Chris, 8 Dec: the colours from the start).
  const hooMade = useRef<string | null>(null);
  useEffect(() => {
    if (mode !== "stretch" || !stretchPreviewOn || !stretchPath) return;
    let live = true;
    const t = window.setTimeout(() => {
      setStretchBusy(true);
      const params = stretchParams(stretch, { ...stretchChoicesHere, quarter: turnRef.current }, stretchPreset, haFound, nbSet, linesFound, dualBandHere, stretchPath, shoFileHere, seestarHere);
      const hooKey = [stretchPath, params.gradient, params.bgAi, params.bgSmoothing, params.deblurStars, params.noiseAi, params.noiseStrength, params.starnetUpsample].join("|");
      const dual = params.palette === "hoo" || params.palette === "hubble";
      // No quick first look any more (Chris, 9 Dec: the simple HOO came up pink and lost the Hubble look):
      // the picture on screen stays until the real HOO / Hubble one is ready.
      const quickFirst = false;
      const show = (p: { histogram: number[]; url: string; width: number; height: number }) => {
        if (!live) return;
        setError((was) => (was && isRcProblem(was) ? null : was)); // it works again, or RC is off
        setStretchHistogram(p.histogram);
        setStretchView({ path: currentPath ?? stretchPath, url: p.url, width: p.width, height: p.height, quarter: params.quarter });
      };
      const full = () =>
        astroStretchPreview(stretchPath, params).then((p) => {
          if (dual) hooMade.current = hooKey;
          show(p);
        });
      (quickFirst ? astroStretchPreview(stretchPath, { ...params, hooQuick: true }).then(show).then(() => (live ? full() : undefined)) : full())
        // One of RC Astro's tools can't run: said until it's closed or put right (26 Dec), as the photo on screen isn't its work.
        .catch((e) => live && (isRcProblem(String(e)) ? setError(String(e)) : setNotice(`Stretch preview: ${e}`)))
        .finally(() => live && setStretchBusy(false));
    }, 40);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [mode, stretchPreviewOn, currentPath, stretchPath, stretchPreset, stretch, stretchChoicesHere, haFound, nbSet, linesFound, dualBandHere, shoFileHere, seestarHere]);
  // Stretch's six preset thumbnails (Chris, 7 Dec), redone when anything before the stretch changes; while
  // the Levels follow the preset, they take the picked preset's black point and midtones.
  const [presetThumbs, setPresetThumbs] = useState<{ id: string; black: number; midtones: number; url: string }[] | null>(null);
  const upstreamKey = useMemo(() => {
    const { black: _b, midtones: _m, white: _w, preset: _p, starnetPreview: _s, stars: _st, nebula: _n, starColour: _sc, blend: _bl, ...rest } = stretchParams(
      stretch,
      stretchChoicesHere,
      stretchPreset,
      haFound,
      nbSet,
      linesFound,
      dualBandHere,
      stretchPath,
      shoFileHere,
      seestarHere,
    );
    return JSON.stringify(rest);
  }, [stretch, stretchChoicesHere, stretchPreset, haFound, nbSet, linesFound, dualBandHere, stretchPath, shoFileHere, seestarHere]);
  useEffect(() => {
    if (mode !== "stretch" || !stretchPath) return;
    let live = true;
    const t = window.setTimeout(() => {
      astroStretchPresets(stretchPath, stretchParams(stretch, stretchChoicesHere, stretchPreset, haFound, nbSet, linesFound, dualBandHere, stretchPath, shoFileHere, seestarHere), STRETCH_PRESETS.map((x) => x.id), 112)
        .then((r) => live && setPresetThumbs(r))
        .catch(() => undefined);
    }, 250);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
    // Only what comes before the stretch: picking a preset or moving Levels doesn't redo them.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode, stretchPath, upstreamKey]);
  // The picture Stretch shows, before its turn: the engine's stretched one, or the linear stack while the first is
  // being made. `turnIn`: the turn it has in it already (the engine puts on the one set when it was asked; a TIFF
  // Stretch rendered, stretched again from its FITS, has its own).
  const linearTurn = currentPath && currentPath !== stretchPath ? (renderedTurns[currentPath] ?? 0) : 0;
  const stretchBase: { image: ViewerImage; turnIn: number } | null =
    mode !== "stretch"
      ? null
      : stretchPreviewOn && stretchView && stretchView.path === currentPath
        ? { image: { path: stretchView.path, imageBase64: stretchView.url, width: stretchView.width, height: stretchView.height, source: "engine" }, turnIn: stretchView.quarter }
        : preview && preview.path === currentPath
          ? { image: preview, turnIn: linearTurn }
          : null;
  // A turn is put on the picture already on screen, here, never by asking the engine again (Chris, 22 Dec: "graxpert
  // seems to hold it up"): a new preview waits for any GraXpert run under way.
  const wantTurn = turnOf(stretchChoices.quarter);
  const turnBy = stretchBase ? turnOf(wantTurn - stretchBase.turnIn) : 0;
  const turnSrc = stretchBase && turnBy !== 0 ? stretchBase.image.imageBase64 : null;
  const [turnedView, setTurnedView] = useState<{ of: string; by: number; src: string | null } | null>(null);
  useEffect(() => {
    if (!turnSrc) {
      setTurnedView(null);
      return;
    }
    let live = true;
    turnImage(turnSrc, turnBy)
      .then((src) => live && setTurnedView({ of: turnSrc, by: turnBy, src }))
      // Couldn't be turned here: shown as it is, rather than nothing new ever showing.
      .catch(() => live && setTurnedView({ of: turnSrc, by: turnBy, src: null }));
    return () => {
      live = false;
    };
  }, [turnSrc, turnBy]);
  // Until the turned one is ready (a moment), what was on screen stays.
  const lastStretchShown = useRef<{ image: ViewerImage; turn: number } | null>(null);
  const turnedHere = turnedView && turnedView.of === turnSrc && turnedView.by === turnBy ? turnedView : null;
  const stretchShown: { image: ViewerImage; turn: number } | null = !stretchBase
    ? null
    : turnBy === 0 || (turnedHere && !turnedHere.src)
      ? { image: stretchBase.image, turn: stretchBase.turnIn }
      : turnedHere?.src
        ? {
            image: {
              ...stretchBase.image,
              imageBase64: turnedHere.src,
              ...(turnBy % 2 ? { width: stretchBase.image.height, height: stretchBase.image.width } : {}),
            },
            turn: wantTurn,
          }
        : lastStretchShown.current?.image.path === currentPath
          ? lastStretchShown.current
          : { image: stretchBase.image, turn: stretchBase.turnIn };
  useEffect(() => {
    lastStretchShown.current = stretchShown;
  });
  const viewerPreview: ViewerImage | null = stretchShown ? stretchShown.image : preview;
  // The turn of the picture on screen: the zoomed-in part is asked for at this one, so it never lands on a picture
  // still the old way up.
  const shownTurn = stretchShown ? stretchShown.turn : wantTurn;
  // Stretch's Before (the linear stack, as Edit's engine shows it) turned to match After.
  const beforeTurn = turnOf(shownTurn - linearTurn);
  const beforeSrc = mode === "stretch" && preview && currentPath && preview.path === currentPath ? preview.imageBase64 : null;
  const [turnedBefore, setTurnedBefore] = useState<{ of: string; turn: number; src: string } | null>(null);
  useEffect(() => {
    if (!beforeSrc || beforeTurn === 0) {
      setTurnedBefore(null);
      return;
    }
    let live = true;
    turnImage(beforeSrc, beforeTurn)
      .then((src) => live && setTurnedBefore({ of: beforeSrc, turn: beforeTurn, src }))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [beforeSrc, beforeTurn]);
  const stretchBefore =
    beforeTurn === 0 ? (preview?.imageBase64 ?? null) : turnedBefore && turnedBefore.of === beforeSrc && turnedBefore.turn === beforeTurn ? turnedBefore.src : null;
  // The handover ends once the TIFF is open with its own preview (or on any error: stretchRendering ends).
  useEffect(() => {
    if (!handover) return;
    if ((currentPath === handover.until && preview?.path === handover.until) || (!stretchRendering && currentPath !== handover.until && !resumePhoto)) setHandover(null);
  }, [handover, currentPath, preview, stretchRendering, resumePhoto]);
  // The Creative panels are on screen: only then do they (and the Depth Scope) ask for the photo's
  // depth, so a photo opened in RAW doesn't run MoGe-2 for them.
  const creativeShown = panelMode === "creative" && !hidden("creative") && mode === "edit" && panelVisible && !libraryView && !gradientTool;
  // Remove is off while the panels are on Creative (Chris, 24 Dec): its depth models and GPU (Smarter)
  // don't both fit on the graphics card.
  const removeOff = panelMode === "creative" && !hidden("creative");
  // For callbacks that need the current tab without re-creating themselves.
  const modeRef = useRef(mode);
  modeRef.current = mode;
  useEffect(() => {
    setVisited((v) => (v[mode] ? v : { ...v, [mode]: true }));
  }, [mode]);
  // A photo's neutral values: the global defaults, with Temperature and Tint
  // starting at its own as-shot white balance once the engine has read it.
  const neutrals: Adjustments = useMemo(
    () => ({ ...defaultsFor(currentPath), ...(currentPath ? asShot[currentPath] : undefined) }),
    [currentPath, asShot],
  );
  const values: Adjustments = useMemo(
    () => ({ ...neutrals, ...(currentPath ? edits[currentPath] : undefined) }) as Adjustments,
    [neutrals, currentPath, edits],
  );
  const curves = (currentPath && curvesByPath[currentPath]) || DEFAULT_CURVES;
  const grade = (currentPath && gradeByPath[currentPath]) || DEFAULT_GRADE;
  const mixer = (currentPath && mixerByPath[currentPath]) || DEFAULT_MIXER;
  const profile = (currentPath && profileByPath[currentPath]) || startProfile;
  // A profile picked for this TIFF, FITS or JPEG in astro Edit (sidecar.ts PROFILE_ON_FINISHED).
  const profileIsOnFinished = Boolean(currentPath && isFinishedPicture(currentPath) && edits[currentPath]?.[PROFILE_ON_FINISHED]);
  const crop = (currentPath && cropByPath[currentPath]) || NO_CROP;
  const removals = (currentPath && removalsByPath[currentPath]) || NO_REMOVALS;
  const gradients = (currentPath && gradientsByPath[currentPath]) || NO_GRADIENTS;
  const creative = useMemo(
    () => normalizeCreative(currentPath ? creativeByPath[currentPath] : undefined),
    [currentPath, creativeByPath],
  );
  // Where the Bokeh focus sits (control depth and metres), for the Depth Scope and the panel's
  // focus line. The subject's median when Auto is on, else the picked point (computed by the engine).
  const [creativeFocus, setCreativeFocus] = useState<{ control: number; metres: number | null } | null>(null);
  useEffect(() => {
    if (!currentPath || !creativeShown) {
      setCreativeFocus(null);
      return;
    }
    let alive = true;
    const path = currentPath;
    const timer = window.setTimeout(() => {
      bokehFocus(path, engineSettingsRef.current, creative.bokeh.focusU, creative.bokeh.focusV, creative.bokeh.focusAuto)
        .then((f) => {
          if (!alive) return;
          setCreativeFocus({ control: f.control, metres: f.sky > 0.5 || !Number.isFinite(f.metres) ? null : f.metres });
        })
        .catch(() => alive && setCreativeFocus(null));
    }, 350);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [currentPath, creativeShown, creative]);
  // The f-number's own sharp zone round that focus (the lens's depth of field), which Focus range widens.
  const [creativeZone, setCreativeZone] = useState<{ near: number; far: number } | null>(null);
  const { mode: bokehMode, aperture: bokehAperture, focal: bokehFocal } = creative.bokeh;
  useEffect(() => {
    if (!currentPath || !creativeFocus) {
      setCreativeZone(null);
      return;
    }
    let alive = true;
    bokehZone(currentPath, { ...DEFAULT_CREATIVE.bokeh, mode: bokehMode, aperture: bokehAperture, focal: bokehFocal }, creativeFocus.control)
      .then((z) => alive && setCreativeZone(z))
      .catch(() => alive && setCreativeZone(null));
    return () => {
      alive = false;
    };
  }, [currentPath, creativeFocus, bokehMode, bokehAperture, bokehFocal]);
  const creativeBand = useMemo(
    () => focusBand(creativeFocus?.control ?? 0.5, creativeZone, creative.bokeh.focusRange),
    [creativeFocus, creativeZone, creative.bokeh.focusRange],
  );
  // The Depth picture over the photo in Creative ("Show depth"): warm near, cool far, with the
  // Bokeh focus band yellow. Made when the toggle is on and the focus or range moves.
  useEffect(() => {
    if (!creativeShowDepth || !creativeShown || !currentPath) {
      setCreativeDepthImage(null);
      return;
    }
    let alive = true;
    const path = currentPath;
    const timer = window.setTimeout(() => {
      const focus = creativeFocus ? creativeFocus.control : null;
      const mask = focus === null ? null : { ...newGradient("depth", { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 }), ...creativeBand, fade: 0.02 };
      depthOverlay(path, mask)
        .then((img) => alive && setCreativeDepthImage(img))
        .catch(() => alive && setCreativeDepthImage(null));
    }, 220);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [creativeShowDepth, creativeShown, currentPath, creative, creativeFocus, creativeBand]);
  // The tint while dragging the scope's planes: the focus yellow, the rest dimmed.
  useEffect(() => {
    if (!creativeTint || !creativeShown || !currentPath || !creativeFocus) {
      setCreativeTintImage(null);
      return;
    }
    let alive = true;
    const path = currentPath;
    bokehTint(path, creativeBand.near, creativeBand.far)
      .then((img) => alive && setCreativeTintImage(img))
      .catch(() => alive && setCreativeTintImage(null));
    return () => {
      alive = false;
    };
  }, [creativeTint, creativeShown, currentPath, creativeBand, creativeFocus]);
  // The photo on screen whose subject is being found (an AI model, 3-4 s of every core), for the
  // "Finding subject" note over the viewer (Chris, 12 Nov). Shown only past 300 ms, so a subject
  // already found (kept with the photo or in the folder's cache) doesn't flash it.
  const [findingSubject, setFindingSubject] = useState<string | null>(null);
  const usesSubjectNow = Boolean(currentPath) && ((values.adaptiveVignette ?? 0) !== 0 || gradients.some(hasSubject));
  useEffect(() => {
    if (!usesSubjectNow || !currentPath) return;
    const path = currentPath;
    let done = false;
    const timer = window.setTimeout(() => {
      if (!done) setFindingSubject(path);
    }, 300);
    // The same search the render waits on (the photo keeps its subject once found), so no extra work.
    void prepareSubject(path)
      .catch(() => false)
      .finally(() => {
        done = true;
        window.clearTimeout(timer);
        setFindingSubject((p) => (p === path ? null : p));
      });
    return () => {
      done = true;
      window.clearTimeout(timer);
      setFindingSubject(null);
    };
  }, [currentPath, usesSubjectNow]);

  // The same for a depth mask: its depth map, found once and kept in the folder's cache (a second
  // or so on a graphics card, more on the CPU), with "Finding depth" over the viewer meanwhile.
  const [findingDepth, setFindingDepth] = useState<string | null>(null);
  // Each photo's depth found (a count): part of the render key, so the picture rendered without it
  // is replaced once it's there.
  const [depthFound, setDepthFound] = useState<Record<string, number>>({});
  const usesDepthNow = Boolean(currentPath) && (gradients.some(hasDepth) || creative.bokeh.enabled || creative.mist.enabled || creative.relight.enabled);
  useEffect(() => {
    if (!usesDepthNow || !currentPath) return;
    const path = currentPath;
    let done = false;
    const timer = window.setTimeout(() => {
      if (!done) setFindingDepth(path);
    }, 300);
    void findDepth(path)
      .catch(() => false)
      .then((found) => {
        // On-screen renders never wait for (or run) the depth model: they go without it until
        // it's found, then this renders the photo again with it.
        if (found && !done) setDepthFound((f) => ({ ...f, [path]: (f[path] ?? 0) + 1 }));
      })
      .finally(() => {
        done = true;
        window.clearTimeout(timer);
        setFindingDepth((p) => (p === path ? null : p));
      });
    return () => {
      done = true;
      window.clearTimeout(timer);
      setFindingDepth(null);
    };
  }, [currentPath, usesDepthNow]);

  // Undo / redo (history.ts): per photo, snapshots of the whole edit.
  const editState = useRef({ edits, curvesByPath, gradeByPath, mixerByPath, profileByPath, cropByPath, removalsByPath, gradientsByPath, creativeByPath });
  editState.current = { edits, curvesByPath, gradeByPath, mixerByPath, profileByPath, cropByPath, removalsByPath, gradientsByPath, creativeByPath };
  const histories = useRef<Record<string, History>>({});
  const snapshotOf = useCallback((path: string): Snapshot => {
    const s = editState.current;
    return {
      edits: s.edits[path],
      curves: s.curvesByPath[path],
      grade: s.gradeByPath[path],
      mixer: s.mixerByPath[path],
      profile: s.profileByPath[path],
      crop: s.cropByPath[path],
      removals: s.removalsByPath[path],
      gradients: s.gradientsByPath[path],
      creative: s.creativeByPath[path],
    };
  }, []);
  // Timelapse: told of each edit (set below, once the timelapse state is made).
  const onFrameEdited = useRef<(path: string) => void>(() => {});
  /** Call before changing a photo's edit; `key` names the control (null: always a new step). */
  const record = useCallback(
    (path: string, key: string | null) => {
      const h = (histories.current[path] ??= newHistory());
      recordChange(h, key, snapshotOf(path), performance.now());
      // Timelapse: editing the frame on screen makes it a keyframe (no question asked).
      onFrameEdited.current(path);
      try {
        // Under the mode its folder was opened in, whichever the home screen is on.
        localStorage.setItem(LAST_PHOTO_KEY + (openFolderSuffix.current ?? memorySuffix.current), path);
      } catch {
        // Not fatal: the start screen just shows the default picture.
      }
    },
    [snapshotOf],
  );
  const restore = useCallback((path: string, snap: Snapshot) => {
    setEdits((prev) => withEntry(prev, path, snap.edits));
    setCurvesByPath((prev) => withEntry(prev, path, snap.curves));
    setGradeByPath((prev) => withEntry(prev, path, snap.grade));
    setMixerByPath((prev) => withEntry(prev, path, snap.mixer));
    setProfileByPath((prev) => withEntry(prev, path, snap.profile));
    setCropByPath((prev) => withEntry(prev, path, snap.crop));
    setRemovalsByPath((prev) => withEntry(prev, path, snap.removals));
    setGradientsByPath((prev) => withEntry(prev, path, snap.gradients));
    setCreativeByPath((prev) => withEntry(prev, path, snap.creative));
    // Readable straight away, in case of another undo before the re-render.
    const s = editState.current;
    editState.current = {
      edits: withEntry(s.edits, path, snap.edits),
      curvesByPath: withEntry(s.curvesByPath, path, snap.curves),
      gradeByPath: withEntry(s.gradeByPath, path, snap.grade),
      mixerByPath: withEntry(s.mixerByPath, path, snap.mixer),
      profileByPath: withEntry(s.profileByPath, path, snap.profile),
      cropByPath: withEntry(s.cropByPath, path, snap.crop),
      removalsByPath: withEntry(s.removalsByPath, path, snap.removals),
      gradientsByPath: withEntry(s.gradientsByPath, path, snap.gradients),
      creativeByPath: withEntry(s.creativeByPath, path, snap.creative),
    };
  }, []);
  const stepHistory = useCallback(
    (direction: "undo" | "redo") => {
      if (!currentPath) return;
      const h = histories.current[currentPath];
      if (!h) return;
      const snap = (direction === "undo" ? undo : redo)(h, snapshotOf(currentPath));
      if (snap) restore(currentPath, snap);
    },
    [currentPath, snapshotOf, restore],
  );
  // TIF layers: picking a layer swaps its edit (and its undo steps) in as the photo's own, the one
  // picked before put away under its layer key. The crop is the photo's, kept whichever is picked.
  const selectTifLayer = useCallback(
    (name: string) => {
      if (!currentPath || !tifSelected || name === tifSelected) return;
      const path = currentPath;
      const was = tifLayerPath(path, tifSelected);
      const next = tifLayerPath(path, name);
      const mine = snapshotOf(path);
      const theirs = snapshotOf(next);
      restore(was, mine);
      restore(path, { ...theirs, crop: mine.crop });
      restore(next, {});
      const h = histories.current;
      const hMine = h[path];
      if (h[next]) h[path] = h[next];
      else delete h[path];
      if (hMine) h[was] = hMine;
      delete h[next];
      setTifLayerSel((prev) => ({ ...prev, [path]: name }));
    },
    [currentPath, tifSelected, snapshotOf, restore],
  );
  // Opening a layered TIFF (again) picks its bottom layer, the Nebula (Chris, 6 Dec): the Stars are
  // edited only once clicked.
  const tifOpened = useRef<string | null>(null);
  useEffect(() => {
    if (!tifLayers || !currentPath) {
      tifOpened.current = null;
      return;
    }
    if (tifOpened.current === currentPath) return;
    tifOpened.current = currentPath;
    if (tifSelected !== tifLayers[0].name) selectTifLayer(tifLayers[0].name);
  }, [currentPath, tifLayers, tifSelected, selectTifLayer]);

  // Copy / paste settings: the ticked groups from one photo onto this photo
  // or every photo in the folder (one undo step each). The ticks are
  // remembered between sessions.
  const [copyGroups, setCopyGroups] = useState<string[]>(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(COPY_GROUPS_KEY) ?? "null");
      if (Array.isArray(saved)) return saved.filter((g): g is string => typeof g === "string");
    } catch {
      // Not fatal: the default groups.
    }
    return DEFAULT_COPY_GROUPS;
  });
  const changeCopyGroups = useCallback((groups: string[]) => {
    setCopyGroups(groups);
    try {
      localStorage.setItem(COPY_GROUPS_KEY, JSON.stringify(groups));
    } catch {
      // Not fatal: forgotten next time.
    }
  }, []);
  // What's copied, and whether it has been pasted since (the Paste button glows until then).
  // The Mac menu bar's Edit → Copy opens the Copy settings menu: a count CopyPasteMenu watches.
  const [copyMenuAsk, setCopyMenuAsk] = useState(0);
  const [copied, setCopied] = useState<{ from: string; snap: Snapshot; groups: string[]; pasted?: boolean } | null>(null);
  // After a paste onto several photos, each is brought up to date in the background as a
  // learned look's photos are (prepareFull), and editing carries on: nothing is locked, at any
  // count (Chris, 4 Dec). A paste with a Subject or depth mask first finds each photo's subject /
  // depth, one at a time; the bar says how far that's got (with Stop). A later paste adds to it.
  const [pasteProgress, setPasteProgress] = useState<{ done: number; total: number; subjects: boolean; depths: boolean } | null>(null);
  // The computer's core count (how many photos a style works out at once).
  const cores = useRef(navigator.hardwareConcurrency || 4);
  useEffect(() => {
    coreCount()
      .then((n) => (cores.current = n))
      .catch(() => undefined);
  }, []);
  const pasteQueue = useRef<{ jobs: { path: string; subject: boolean; depth: boolean }[]; done: number; total: number; subjects: boolean; depths: boolean; running: number }>({
    jobs: [],
    done: 0,
    total: 0,
    subjects: false,
    depths: false,
    running: 0,
  });
  // A photo's settings as the viewer renders them (and keys its pictures by), given its
  // as-shot white balance if known: the same as `engineSettings` for the open photo.
  const asShotRef = useRef(asShot);
  asShotRef.current = asShot;
  const viewSettingsFor = useCallback(
    (path: string, shot: { temperature: number; tint: number } | undefined): RenderSettings => {
      const s = snapshotOf(path);
      return engineSettingsFrom(
        { ...defaultsFor(path), ...shot, ...s.edits } as Adjustments,
        Boolean(shot),
        s.profile ?? startProfileRef.current,
        s.mixer ?? DEFAULT_MIXER,
        s.curves ?? DEFAULT_CURVES,
        s.grade ?? DEFAULT_GRADE,
        s.crop ?? NO_CROP,
        s.removals ?? NO_REMOVALS,
        s.gradients ?? NO_GRADIENTS,
        s.creative ?? DEFAULT_CREATIVE,
      );
    },
    [snapshotOf],
  );
  // The loupe's compare button: the photo with no edit, rendered by RapidOne (as Lightroom's Before:
  // the default look, with the photo's crop so it fills the same frame as After), made the first time
  // it's held and kept (per crop); or, set by a right-click on the button, the camera's own JPEG.
  const [compareWith, setCompareWithState] = useState<"before" | "camera">(() => {
    try {
      return localStorage.getItem("rapidone.compareWith") === "camera" ? "camera" : "before";
    } catch {
      return "before";
    }
  });
  const setCompareWith = useCallback((mode: "before" | "camera") => {
    setCompareWithState(mode);
    try {
      localStorage.setItem("rapidone.compareWith", mode);
    } catch {
      // Not fatal: forgotten next time.
    }
  }, []);
  // The open photo whose saved edit has loaded (set where the edit loads, below): renders wait for it.
  const [editLoadedPath, setEditLoadedPath] = useState<string | null>(null);
  const beforeCache = useRef(new Map<string, string>());
  const [beforePreview, setBeforePreview] = useState<{ path: string; imageBase64: string } | null>(null);
  const requestBefore = useCallback((path: string | null) => {
    if (!path) return;
    // The photo's geometry stays (crop, keystone and rotation, lens corrections), so Before has
    // After's exact frame; only the look goes back to the defaults.
    const snap = snapshotOf(path);
    const crop = snap.crop ?? NO_CROP;
    const geometry = Object.fromEntries(
      [...BEFORE_KEEPS].flatMap((k) => (snap.edits?.[k] !== undefined ? [[k, snap.edits[k]]] : [])),
    );
    const key = `${path}\n${JSON.stringify(crop)}\n${JSON.stringify(geometry)}`;
    const kept = beforeCache.current.get(key);
    if (kept) return setBeforePreview({ path, imageBase64: kept });
    // A Before for another frame isn't shown meanwhile (it wouldn't fit); After stays until it lands.
    setBeforePreview(null);
    const shot = asShotRef.current[path];
    const plain = engineSettingsFrom(
      { ...defaultsFor(path), ...shot, ...geometry } as Adjustments,
      Boolean(shot),
      startProfileRef.current,
      DEFAULT_MIXER,
      DEFAULT_CURVES,
      DEFAULT_GRADE,
      crop,
      NO_REMOVALS,
      NO_GRADIENTS,
    );
    // Not kept in the folder's cache (no key): that's the edited picture's place.
    void renderPreview(path, plain, undefined, false)
      .then((p) => {
        const cache = beforeCache.current;
        cache.set(key, p.imageBase64);
        while (cache.size > 12) cache.delete(cache.keys().next().value!);
        setBeforePreview({ path, imageBase64: p.imageBase64 });
      })
      .catch(() => undefined);
  }, [snapshotOf]);

  // The white balance to render a photo with ahead of time: its as-shot one once known, else its
  // own edit's (a style or paste sets it), so a photo never opened isn't rendered as shot instead.
  const renderShot = (path: string) => {
    const known = asShotRef.current[path];
    const e = editState.current.edits[path];
    return known ?? (e?.temperature != null ? { temperature: e.temperature, tint: e.tint ?? 0 } : undefined);
  };
  keySettingsRef.current = (path: string) => viewSettingsFor(path, renderShot(path));
  // A photo brought up to date with its edit: one render (at background priority, refresh_photo's
  // own threads) makes its thumbnail and its full picture, the latter kept for the loupe (memory and
  // the folder's cache) so opening it shows the edit at once. Skipped if that's already the case.
  // Whether a photo's kept picture (memory, else the folder's cache on disk) is already its current
  // edit's: then it's marked ready with no render. The disk is asked too (just the key, not the
  // picture), as memory keeps only the last 40: without it an up-to-date photo was rendered again.
  const alreadyRendered = async (path: string): Promise<boolean> => {
    const shot0 = asShotRef.current[path];
    if (sameEdit(previewCache.current.get(path)?.key, JSON.stringify(viewSettingsFor(path, shot0)))) {
      markReady([path], true);
      return true;
    }
    const disk = await cachedPreviewKey(path).catch(() => null);
    if (!disk) return false;
    const [key, kelvin, tint] = disk;
    const shot = shot0 ?? (kelvin != null && tint != null ? { temperature: Math.round(kelvin), tint: Math.round(tint) } : undefined);
    if (!sameEdit(key, JSON.stringify(viewSettingsFor(path, shot)))) return false;
    markReady([path], true);
    return true;
  };
  const renderFull = async (path: string) => {
    const shot0 = asShotRef.current[path];
    if (await alreadyRendered(path)) return;
    // The edit it's rendered with. Changed while it rendered (editing carries on during a look's
    // or a paste's updates), the picture is dropped: kept, it would be filed under the new
    // edit's key and shown for it. The viewer (open photo) or a later update renders it again.
    const editBefore = JSON.stringify(snapshotOf(path));
    const done = await refreshPhoto(path, viewSettingsFor(path, renderShot(path))).catch(() => null);
    if (!done) return;
    if (JSON.stringify(snapshotOf(path)) !== editBefore) return;
    setPhotosByPath((prev) => (prev[path] ? { ...prev, [path]: { ...prev[path], thumbBase64: done.thumb } } : prev));
    // Kept under the key the viewer will look for (with the as-shot white balance the render read,
    // if it wasn't known).
    const p = done.preview;
    const shot = shot0 ?? (p.asShotTemperature != null && p.asShotTint != null ? { temperature: Math.round(p.asShotTemperature), tint: Math.round(p.asShotTint) } : undefined);
    if (!shot0 && shot) setAsShot((prev) => (prev[path] ? prev : { ...prev, [path]: shot }));
    const key = JSON.stringify(viewSettingsFor(path, shot));
    rememberPreview(path, key, { ...p, source: "engine", pending: false });
    markReady([path], true);
    await cachePreview(path, key, p).catch(() => undefined);
  };
  // A style's photos: each brought up to date in the background, one at a time (each render already
  // uses every core), nearest the photo on screen first, waiting while a slider moves or a paste is
  // being brought up to date, with no bar: editing carries on meanwhile.
  const fullQueue = useRef<{ paths: Set<string>; running: boolean }>({ paths: new Set(), running: false });
  // For the folder read (declared above prepareFull).
  const prepareFullRef = useRef<(paths: string[]) => void>(() => {});
  const prepareFull = useCallback((paths: string[]) => {
    const f = fullQueue.current;
    for (const p of paths) f.paths.add(p);
    // Every photo checked at once: those already up to date are marked straight away and leave the
    // line, rather than waiting their turn behind photos that do need a render.
    for (const p of paths) void alreadyRendered(p).then((current) => current && f.paths.delete(p));
    if (f.running) return;
    f.running = true;
    void (async () => {
      while (f.paths.size) {
        while ((interactingRef.current || pasteQueue.current.running > 0 || pasteQueue.current.jobs.length > 0) && f.paths.size)
          await new Promise((r) => setTimeout(r, 150));
        const order = new Map(photosRef.current.map((p, i) => [p.path, i]));
        const here = order.get(currentPathRef.current ?? "") ?? 0;
        let path = "";
        let best = Infinity;
        for (const p of f.paths) {
          const d = Math.abs((order.get(p) ?? Infinity) - here);
          if (d < best || !path) [best, path] = [d, p];
        }
        f.paths.delete(path);
        // Memory low: a pause before each, so memory can come back and the line still finishes.
        if (memoryLowRef.current) await new Promise((r) => setTimeout(r, 2000));
        if (order.has(path)) await renderFull(path);
      }
      f.running = false;
    })();
    // Refs and stable callbacks only.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  prepareFullRef.current = prepareFull;
  const refreshPasted = useCallback((paths: string[], subject: boolean, depth: boolean) => {
    // Nothing to find first: straight to the learned look's queue (no bar, as a look has none).
    if (!subject && !depth) {
      prepareFull(paths);
      return;
    }
    const q = pasteQueue.current;
    // A photo already waiting is done once, with whatever it has by then.
    const fresh = paths.filter((p) => !q.jobs.some((j) => j.path === p));
    q.total += fresh.length;
    if (fresh.length === 0) return;
    q.jobs.push(...fresh.map((path) => ({ path, subject, depth })));
    q.subjects ||= subject;
    q.depths ||= depth;
    setPasteProgress({ done: q.done, total: q.total, subjects: q.subjects, depths: q.depths });
    const work = async () => {
      while (q.jobs.length) {
        // Not while a slider moves (as the look's queue), so its quick frames keep the computer.
        while (interactingRef.current && q.jobs.length) await new Promise((r) => setTimeout(r, 150));
        if (!q.jobs.length) break;
        const job = q.jobs.shift()!;
        // Memory low: a pause before each, as the look's queue.
        if (memoryLowRef.current) await new Promise((r) => setTimeout(r, 2000));
        if (job.subject) await findSubject(job.path).catch(() => false);
        if (job.depth) await findDepth(job.path).catch(() => false);
        // Its thumbnail and full picture: the look's queue (it waits until this queue is empty).
        prepareFull([job.path]);
        q.done++;
        setPasteProgress({ done: q.done, total: q.total, subjects: q.subjects, depths: q.depths });
      }
      q.running--;
      if (q.running > 0) return;
      q.done = 0;
      q.total = 0;
      q.subjects = false;
      q.depths = false;
      setPasteProgress(null);
    };
    // One at a time: each finding already uses every core.
    while (q.running < 1 && q.running < q.jobs.length) {
      q.running++;
      void work();
    }
  }, [prepareFull]);
  // Stop: the photo being done finishes, the rest are left (their settings stay pasted).
  const stopRefreshing = useCallback(() => {
    const q = pasteQueue.current;
    q.total -= q.jobs.length;
    q.jobs = [];
    setPasteProgress((p) => (p ? { ...p, total: q.total } : p));
  }, []);
  const copySettings = useCallback(() => {
    if (!currentPath || copyGroups.length === 0) return;
    const from = currentPath;
    const snap = snapshotOf(from);
    const groups = copyGroups;
    const notice = `Copied ${groups.length} setting group${groups.length === 1 ? "" : "s"} from ${baseName(from)}.`;
    // A mask with + / − shapes and a subject in it is copied with this photo's subject as a fixed
    // shape (frozen), so it never adapts to another photo; only a Subject layer on its own does.
    // Copied once the shape is in hand, so a paste can't go out before it's frozen.
    const combined = (snap.gradients ?? []).some((g) => (g.parts?.length ?? 0) > 0 && hasSubject(g));
    if (!groups.includes("gradients") || !combined) {
      setCopied({ from, snap, groups });
      setNotice(notice);
      return;
    }
    void subjectSnapshot(from)
      .catch(() => null)
      .then((frozen) => {
        if (!frozen) {
          setError(`Couldn't copy the masks from ${baseName(from)}: its subject wasn't found, so a mask with + / − shapes can't be fixed to it.`);
          return;
        }
        const freeze = (g: Gradient): Gradient => (g.kind === "subject" && !g.frozen ? { ...g, frozen } : g);
        const gradients = (snap.gradients ?? []).map((g) =>
          (g.parts?.length ?? 0) > 0 && hasSubject(g) ? { ...freeze(g), parts: g.parts?.map((p) => ({ ...p, shape: freeze(p.shape) })) } : g,
        );
        setCopied({ from, snap: { ...snap, gradients }, groups });
        setNotice(notice);
      });
  }, [currentPath, copyGroups, snapshotOf]);
  // Loads photos' saved edits (their .rpd, as opening them does: ensureEditLoaded, below) before a
  // batch changes them. Without it a photo not opened since the folder was read counted as having no
  // edit, and the batch's change was saved over its real one (23 Oct: a Level all wiped the look
  // from 506 photos' .rpd files).
  const loadEditsRef = useRef<(paths: string[]) => Promise<void>>(async () => {});
  const pasteSettings = useCallback(
    (scope: "photo" | "selected" | "all") => {
      if (!copied) return;
      // Selected: the photos picked in the filmstrip or library (Ctrl / Shift-click), or the open one.
      const chosen = scope === "selected" && selection.size > 0 ? photos.filter((p) => selection.has(p.path)).map((p) => p.path) : null;
      const paths = (scope === "all" ? photos.map((p) => p.path) : (chosen ?? (currentPath ? [currentPath] : []))).filter((p) => p !== copied.from);
      // Nothing but the photo copied from (still the open one, or the only one picked): said so,
      // rather than nothing happening (public issue #8).
      if (paths.length === 0) {
        setNotice(
          scope === "all"
            ? "Nothing to paste to: this folder has no other photos."
            : keyLabel("Nothing to paste to: open another photo, or pick photos in the filmstrip or library (Ctrl / Shift-click), then paste."),
        );
        return;
      }
      setCopied((c) => (c && !c.pasted ? { ...c, pasted: true } : c));
      // Their saved edits first (see loadEditsRef), then the paste on top of them.
      void (async () => {
        await loadEditsRef.current(paths);
        for (const p of paths) {
          record(p, null);
          restore(p, pasteSnapshot(copied.snap, snapshotOf(p), copied.groups));
        }
        // People parts masks (and parts) are found again on each photo pasted to, as a subject mask
        // is: its own face, hair, clothes, not the copied photo's shapes; so is a People mask of some
        // people (the same numbers: Person 1 is the leftmost on each photo). One photo at a time.
        const isParts = (g: Gradient) => g.kind === "parts" && (g.peopleParts?.length ?? 0) > 0;
        const isSome = (g: Gradient) => g.kind === "subject" && (g.people?.length ?? 0) > 0;
        const refind = (g: Gradient) => isParts(g) || isSome(g);
        if (copied.groups.includes("gradients") && copied.snap.gradients?.some((g) => refind(g) || g.parts?.some((q) => refind(q.shape)))) {
          for (const p of paths) {
            const found = async (g: Gradient): Promise<Gradient> =>
              isParts(g)
                ? { ...g, frozen: (await partsMaskOf(p, g.peopleParts ?? [], g.people).catch(() => null)) ?? undefined }
                : isSome(g)
                  ? { ...g, frozen: (await peopleSubject(p, g.people ?? []).catch(() => null)) ?? undefined }
                  : g;
            const now = snapshotOf(p);
            const gradients = await Promise.all(
              (now.gradients ?? []).map(async (g) => ({ ...(await found(g)), parts: g.parts ? await Promise.all(g.parts.map(async (q) => ({ ...q, shape: await found(q.shape) }))) : g.parts })),
            );
            restore(p, { ...snapshotOf(p), gradients });
          }
        }
        markReady(paths, false);
        // Several photos: each brought up to date in the background (its subject, if a subject
        // mask was pasted, and its thumbnail), the progress bar saying how far it's got. The photo
        // copied from is done first too, so it looks the same as the others in the filmstrip and library.
        if (paths.length > 1 || (paths.length === 1 && paths[0] !== currentPath)) {
          const source = photos.some((p) => p.path === copied.from) ? [copied.from] : [];
          // Finding the subject is only needed for a Subject layer that adapts (none frozen in it);
          // the depth map for a depth layer (each photo's own).
          const live = (g: Gradient) => g.kind === "subject" && !g.frozen;
          const adapts = Boolean(copied.snap.gradients?.some((g) => live(g) || g.parts?.some((p) => live(p.shape))));
          const depth = Boolean(copied.snap.gradients?.some(hasDepth));
          refreshPasted([...source, ...paths], copied.groups.includes("gradients") && adapts, copied.groups.includes("gradients") && depth);
        }
        if (paths.length > 1 || scope === "all") setNotice(`Pasted ${baseName(copied.from)}'s settings to ${paths.length} photo${paths.length === 1 ? "" : "s"}.`);
      })();
    },
    [copied, photos, currentPath, record, restore, snapshotOf, selection, refreshPasted],
  );

  // The photo's ISO and aperture, in Curves' corner.
  const [shotLabel, setShotLabel] = useState<string | null>(null);
  useEffect(() => {
    setShotLabel(null);
    if (!currentPath) return;
    let cancelled = false;
    shotDetails(currentPath)
      .then((d) => {
        if (cancelled) return;
        const parts = [d.iso ? `ISO ${d.iso}` : null, d.aperture ? `f/${Math.round(d.aperture * 10) / 10}` : null].filter(Boolean);
        setShotLabel(parts.length ? parts.join(" · ") : null);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [currentPath]);

  // Histogram of the current preview, for behind the curve. A new photo clears it; a new render of
  // the same photo keeps the old one up until its own is counted (cleared on every render, it blinked
  // out for the whole of a slider drag), and the quick frames during a drag aren't counted at all.
  const histogramPath = useRef<string | null>(null);
  useEffect(() => {
    const path = preview?.path ?? null;
    if (path !== histogramPath.current) setHistogram(null);
    histogramPath.current = path;
    if (!preview || preview.interactive) return;
    let cancelled = false;
    computeHistogram(preview.imageBase64)
      .then((h) => !cancelled && setHistogram(h))
      .catch(() => {
        // No histogram is fine - the curve still works without one.
      });
    return () => {
      cancelled = true;
    };
  }, [preview]);

  // The folder read wanted now (on its events). From the clock, so a reload can't reuse a number.
  const scanRef = useRef(Date.now());

  // Scan events: thumbnails arrive one by one (hundreds a second once they're cached), so they're
  // gathered and put on screen in batches about ten times a second, not one update (a copy of the
  // whole list) each.
  useEffect(() => {
    let arrived: (PhotoInfo & { scan: number })[] = [];
    let progress: ScanProgress | null = null;
    // The highest count of this scan so far: the reading threads each take a number, then send it,
    // so a lower one can arrive after a higher one (the count jumped back and forth, 25 Oct).
    let highest: ScanProgress | null = null;
    let timer: number | null = null;
    const flush = () => {
      timer = null;
      // Only this read's: another folder may have been opened since these arrived.
      const batch = arrived.filter((p) => p.scan === scanRef.current);
      arrived = [];
      if (batch.length) {
        setPhotosByPath((prev) => {
          const next = { ...prev };
          for (const p of batch) next[p.path] = p;
          return next;
        });
        // Their saved pictures still current: the sparkle back after a reopen.
        const rendered = batch.filter((p) => p.rendered).map((p) => p.path);
        if (rendered.length) markReady(rendered, true);
        // A batch (Denoise all, a style, a preset) stopped before it got to them (the app closed):
        // their pictures carry on in the background.
        const unfinished = batch.filter((p) => !p.rendered && p.edited && (p.denoised || (p.look && p.look.from !== "xmp"))).map((p) => p.path);
        // Their saved edits read first (see loadEditsRef), so each renders with its own edit.
        if (unfinished.length) void loadEditsRef.current(unfinished).then(() => prepareFullRef.current(unfinished));
      }
      if (progress) {
        if (progress.scan === scanRef.current) setProgress(progress);
        progress = null;
      }
    };
    const soon = () => {
      if (timer === null) timer = window.setTimeout(flush, 100);
    };
    const unlisteners = [
      onPhotoReady((photo) => {
        if (photo.scan !== scanRef.current) return;
        arrived.push(photo);
        soon();
      }),
      onScanProgress((p) => {
        if (p.scan !== scanRef.current) return;
        // A new scan starts at 0 (or has another total); within one, the count only goes up.
        if (highest && p.done !== 0 && p.total === highest.total && p.done < highest.done) return;
        highest = p;
        progress = p;
        // The last one (done) at once, so the bar never lingers.
        if (p.done >= p.total) flush();
        else soon();
      }),
    ];
    return () => {
      if (timer !== null) clearTimeout(timer);
      unlisteners.forEach((u) => void u.then((fn) => fn()));
    };
  }, []);

  // The engine hears which photo is open before anything is asked for it (this runs before the
  // photo's own loading below), so work for photos already left gives up (commands.rs OPEN_PHOTO).
  useEffect(() => {
    void setOpenPhoto(currentPath ?? "").catch(() => undefined);
  }, [currentPath]);

  // Select the first photo once the scan has produced any.
  useEffect(() => {
    if (!currentPath && photos.length > 0) setCurrentPath(photos[0].path);
  }, [photos, currentPath]);

  // The last engine picture of each photo seen, with the settings it was
  // rendered with (JSON), most recently used last: flicking back and forth
  // shows them at once instead of developing again.
  const previewCache = useRef(new Map<string, { key: string; image: ViewerImage }>());
  // thumbFromRender (declared further down): a render's picture as the photo's thumbnail.
  const thumbFromRenderRef = useRef<(path: string, image: string) => void>(() => {});
  const PREVIEW_CACHE_SIZE = 40;
  // The computer's memory is low (memguard.rs, checked once a second): the pictures kept here are
  // dropped too (the open photo's stays), it's said once, and the background renders go slower so
  // they finish rather than fill memory.
  const memoryLowRef = useRef(false);
  // When it was last said: at most once every ten minutes, so memory hovering near the line doesn't
  // keep taking the notice bar from other messages.
  const memoryToldAt = useRef(0);
  useEffect(() => {
    const un = onMemoryLow((m) => {
      memoryLowRef.current = m.low;
      if (!m.low) return;
      const keep = currentPathRef.current;
      for (const p of [...previewCache.current.keys()]) if (p !== keep) previewCache.current.delete(p);
      beforeCache.current.clear();
      if (Date.now() - memoryToldAt.current < 10 * 60 * 1000) return;
      memoryToldAt.current = Date.now();
      setNotice("Your computer's memory is nearly full, so RapidOne has freed its picture memory and is working more slowly. Closing other programs will help.");
    });
    return () => void un.then((fn) => fn());
  }, []);
  // Photos whose full picture (loupe and thumbnail) is rendered with their current edit: a sparkle on
  // their thumbnail (the Teach / apply look icon), so a style or paste going through a folder shows
  // where it's got. Off when a photo's edit changes, on when its render lands.
  const [ready, setReady] = useState<ReadonlySet<string>>(new Set());
  // Which photos Auto levelled (1) or levelled and keystoned (2): their icons under the sparkle.
  const autoTransforms = useMemo(() => {
    const out: Record<string, number> = {};
    for (const [p, e] of Object.entries(edits)) if (e?.autoTransform) out[p] = e.autoTransform;
    return out;
  }, [edits]);
  // Where each photo's look came from (a style, a preset, its XMP): the thumbnail's sparkle or palette.
  // Styles and presets are kept in its .rpd (`look`); an XMP's is known from the .rpd's origin.
  const [looks, setLooks] = useState<Record<string, PhotoLook>>({});
  const looksRef = useRef(looks);
  looksRef.current = looks;
  const setLook = useCallback((paths: string[], look: PhotoLook) => {
    setLooks((prev) => ({ ...prev, ...Object.fromEntries(paths.map((p) => [p, look])) }));
  }, []);
  // Shown: what the folder read said (photos not opened yet), then what's known since.
  const shownLooks = useMemo(() => {
    const out: Record<string, PhotoLook> = {};
    for (const photo of allPhotos) if (photo.look) out[photo.path] = photo.look;
    return { ...out, ...looks };
  }, [allPhotos, looks]);
  // Loaded edits say for themselves; photos not opened yet, what the folder read said.
  const denoisedPaths = useMemo(() => {
    const out = new Set<string>();
    for (const photo of allPhotos) {
      const e = edits[photo.path];
      if (e ? (e.noise ?? 0) > 0 : photo.denoised) out.add(photo.path);
    }
    return out;
  }, [allPhotos, edits]);
  const markReady = useCallback((paths: string[], on: boolean) => {
    setReady((prev) => {
      const next = new Set(prev);
      for (const p of paths) {
        if (on) next.add(p);
        else next.delete(p);
      }
      return next.size === prev.size && paths.every((p) => prev.has(p) === on) ? prev : next;
    });
  }, []);
  const rememberPreview = (path: string, key: string, image: ViewerImage) => {
    const cache = previewCache.current;
    cache.delete(path);
    cache.set(path, { key, image });
    while (cache.size > PREVIEW_CACHE_SIZE) cache.delete(cache.keys().next().value!);
  };
  // The current photo's engine settings key (set where it's computed, below).
  const engineKeyRef = useRef("");
  const photosRef = useRef(photos);
  photosRef.current = photos;
  const allPhotosRef = useRef(allPhotos);
  allPhotosRef.current = allPhotos;

  // Load the current photo, ignoring stale responses. The camera's embedded
  // JPEG arrives first (it's quick) and is kept for the compare button; our
  // own engine's development replaces it as soon as it's ready. JPEG-only
  // files, or RAWs the engine can't handle yet, stay on the camera image.
  //
  // A photo seen before shows its last engine picture straight away (from
  // `previewCache`, or the folder's own cache on disk after a reopen); it's
  // re-rendered only if its edit has changed since.
  useEffect(() => {
    if (!currentPath) return;
    const path = currentPath;
    let cancelled = false;
    let engineArrived = false;
    let shown = false;
    // RAW, TIFF and JPEG all go through the engine (imagefile.rs opens the last two).
    const isRaw = true;
    setCameraPreview(null);
    getFullPreview(path)
      .then((p) => {
        if (cancelled) return;
        setCameraPreview(p);
        // A RAW's camera JPEG only stands in until the engine's picture arrives.
        if (!engineArrived && !shown) setPreview({ ...p, source: "camera", pending: isRaw });
      })
      .catch((e) => !cancelled && !String(e).includes("moved on to another photo") && setError(`Couldn't load preview: ${e}`));
    void (async () => {
      let cached = previewCache.current.get(path);
      if (!cached && isRaw) {
        const disk = await cachedPreview(path).catch(() => null);
        if (cancelled) return;
        if (disk) {
          const p = disk.preview;
          if (p.asShotTemperature != null && p.asShotTint != null) {
            setAsShot((prev) => ({ ...prev, [path]: { temperature: Math.round(p.asShotTemperature!), tint: Math.round(p.asShotTint!) } }));
          }
          rememberPreview(path, disk.key, { ...p, source: "engine", pending: false });
          cached = previewCache.current.get(path);
        }
      }
      if (cached) {
        shown = true;
        setPreview({ ...cached.image, pending: !sameEdit(cached.key, engineKeyRef.current) });
      }
      // Decode the neighbours either side in the background, so stepping to them skips the RAW decode.
      const prefetchNeighbours = async () => {
        // This photo's subject mask first, if its edit uses it (the subject-aware vignette, or a mask
        // with the subject in it). Only then: it's an AI model taking 3-4 s of every core, which
        // held up the photo's own render on every photo change (23 Oct). The render finds it itself
        // if it turns out to be needed.
        const st = editState.current;
        const usesSubject =
          (st.edits[currentPath]?.adaptiveVignette ?? 0) !== 0 || (st.gradientsByPath[currentPath] ?? []).some(hasSubject);
        if (!cancelled && usesSubject) await prepareSubject(currentPath).catch(() => false);
        const list = photosRef.current;
        const i = list.findIndex((p) => p.path === currentPath);
        for (const n of [list[i + 1], list[i - 1]]) {
          if (cancelled || !n) continue;
          // Memory low (memguard.rs): neighbours aren't made ahead (the next flush would drop them).
          if (memoryLowRef.current) break;
          await prefetchScene(n.path).catch(() => {});
          // With Noise on, clean it too, so it shows at once when stepped to.
          if (!cancelled && (editState.current.edits[n.path]?.noise ?? 0) > 0) await prepareNoise(n.path).catch(() => {});
          if (!cancelled) await prerender(n.path);
        }
      };
      // A neighbour's edited picture, made ahead (as pasted settings are, below), so stepping to it
      // shows RapidOne's render at once rather than the camera JPEG and then a swap.
      const prerender = async (path: string) => {
        // Never while a slider moves: that photo's renders come first.
        while (interactingRef.current && !cancelled) await new Promise((r) => setTimeout(r, 150));
        if (cancelled) return;
        // Its saved edit first, as opening it would load it: without it the render (and the
        // picture saved for it) was the photo unedited.
        await ensureEditLoaded(path, true);
        await new Promise((r) => setTimeout(r, 0));
        if (cancelled) return;
        const shot0 = asShotRef.current[path];
        const kept = previewCache.current.get(path);
        if (kept && sameEdit(kept.key, JSON.stringify(viewSettingsFor(path, shot0)))) {
          // Its film strip / library thumbnail from the same picture (only an edited photo's changes).
          thumbFromRenderRef.current(path, kept.image.imageBase64);
          return markReady([path], true);
        }
        // Not in memory (it's empty after a reopen): the folder's kept picture, if it's this edit's, is
        // taken rather than rendered again (Chris, 24 Dec).
        const disk = kept ? null : await cachedPreview(path).catch(() => null);
        if (cancelled) return;
        if (disk) {
          const d = disk.preview;
          const diskShot = shot0 ?? (d.asShotTemperature != null && d.asShotTint != null ? { temperature: Math.round(d.asShotTemperature), tint: Math.round(d.asShotTint) } : undefined);
          const diskKey = JSON.stringify(viewSettingsFor(path, diskShot));
          if (sameEdit(disk.key, diskKey)) {
            if (!shot0 && diskShot) setAsShot((prev) => (prev[path] ? prev : { ...prev, [path]: diskShot }));
            rememberPreview(path, diskKey, { ...d, source: "engine", pending: false });
            thumbFromRenderRef.current(path, d.imageBase64);
            return markReady([path], true);
          }
        }
        // At background priority: the photo on screen comes first.
        const used = JSON.stringify(viewSettingsFor(path, renderShot(path)));
        const p = await renderPreview(path, viewSettingsFor(path, renderShot(path)), undefined, false, undefined, true).catch(() => null);
        if (!p) return;
        // Kept under the key the viewer will look for (with the as-shot white balance the render read).
        const shot = shot0 ?? (p.asShotTemperature != null && p.asShotTint != null ? { temperature: Math.round(p.asShotTemperature), tint: Math.round(p.asShotTint) } : undefined);
        if (!shot0 && shot) setAsShot((prev) => (prev[path] ? prev : { ...prev, [path]: shot }));
        const key = JSON.stringify(viewSettingsFor(path, shot));
        rememberPreview(path, key, { ...p, source: "engine", pending: false });
        markReady([path], true);
        // Its thumbnail too, so the film strip catches up as you move through the photos; not if its edit
        // changed while this rendered (a style, a paste): that newer thumbnail stays.
        if (JSON.stringify(viewSettingsFor(path, renderShot(path))) === used) thumbFromRenderRef.current(path, p.imageBase64);
        await cachePreview(path, key, p).catch(() => undefined);
      };
      if (isRaw && cached) {
        // Seen before: only make sure the engine still holds it, for the next slider move.
        void prefetchScene(currentPath)
          .catch(() => {})
          .then(prefetchNeighbours);
      } else if (isRaw) {
        developPreview(path)
          .then((p) => {
            engineArrived = true;
            if (cancelled) return;
            // The first develop is unedited: if the photo has an edit, keep it as a
            // stand-in until the edited render lands, rather than flash it.
            const s = editState.current;
            const path = p.path;
            const edited =
              Object.keys(s.edits[path] ?? {}).length > 0 ||
              Boolean(s.curvesByPath[path] || s.gradeByPath[path] || s.mixerByPath[path] || s.profileByPath[path] || s.removalsByPath[path]?.length || s.gradientsByPath[path]?.length || hasCreative(s.creativeByPath[path]));
            setPreview({ ...p, source: "engine", pending: edited });
            const shot = { temperature: p.asShotTemperature, tint: p.asShotTint };
            if (shot.temperature != null && shot.tint != null) {
              setAsShot((prev) => ({ ...prev, [p.path]: { temperature: Math.round(shot.temperature!), tint: Math.round(shot.tint!) } }));
            }
            void prefetchNeighbours();
          })
          .catch((e) => {
            // Given up because another photo was opened first (commands.rs MOVED_ON): not a failure.
            if (String(e).includes("moved on to another photo")) return;
            // Not fatal: the camera image stays up (now as the picture) and is labelled as such.
            if (!cancelled) setPreview((prev) => (prev && prev.path === path ? { ...prev, pending: false } : prev));
          });
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [currentPath]);

  // Engine re-renders for slider changes, latest-wins: at most one render in
  // flight; when it lands, if the slider has moved on, render the newest
  // value next. Intermediate values are skipped, never queued up.
  const engineReady = preview?.source === "engine" && preview.path === currentPath;
  // Patch's tool open (PatchOverlay, below): declared here, as the engine's settings need it.
  const [patchTool, setPatchTool] = useState(false);
  // Bokeh's refine brush (Creative): Keep sharp / Blur painted on the whole photo, as the masks' brush.
  const [bokehBrush, setBokehBrush] = useState(false);
  // The whole photo's full-size Creative change (Relight, Mist, Bokeh) is made in the background for
  // zoomed-in views; when it lands the zoomed view is asked for again, now cropped from it.
  const [creativeFull, setCreativeFull] = useState(0);
  useEffect(() => {
    const off = listen<{ path?: string }>("creative-full", () => setCreativeFull((v) => v + 1));
    return () => void off.then((f) => f());
  }, []);
  // The settings the engine renders; extend this as sliders move into the engine.
  // Only the sliders the engine renders (ENGINE_SLIDERS); a stable key so the
  // effect re-runs exactly when one of them changes.
  const engineSettingsRaw = engineSettingsFrom(
    values,
    Boolean(currentPath && asShot[currentPath]),
    profile,
    mixer,
    curves,
    grade,
    // While cropping, the whole photo (only its quarter turns) under the frame. Masks, Patch, Remove
    // and Bokeh's brush show the photo as edited: their marks live on the whole upright photo and are
    // drawn through the crop, straighten, turns and keystone (Viewer's frame, photoFrame.ts).
    cropping ? { ...NO_CROP, quarter: crop.quarter } : crop,
    removals,
    gradients,
    creative,
  );
  // The tools that mark the photo keep its keystone too (Chris, 29 Nov: "it needs to show crop
  // rotation and everything"); their overlays follow it through Viewer's frame.
  const engineSettings = engineSettingsRaw;
  // A layered TIFF's picture also depends on which layer holds the photo's edit and which are hidden.
  const tifKey = tifLayers && currentPath ? `|layers${JSON.stringify([tifSelected, tifLayerHidden[currentPath] ?? []])}` : "";
  const engineKey = JSON.stringify(engineSettings) + (usesDepthNow && currentPath ? `|depth${depthFound[currentPath] ?? 0}` : "") + tifKey;
  // TIF layers: each layer as the engine renders it, bottom first; the picked one with `settings`
  // (the photo's own), the others with their own edit (the file's defaults, as a TIFF) and the
  // photo's crop. Null for any photo that isn't a layered TIFF in astro mode.
  const tifLayerRenders = (path: string, settings: RenderSettings, listed?: TifLayer[] | null): LayerRender[] | null => {
    const layers = shownOnlyInAstro(homeMode, "tifLayers") ? (listed ?? tifLayersByPath[path]) : null;
    if (!layers) return null;
    const sel = tifLayerSel[path] ?? layers[0].name;
    const off = tifLayerHidden[path] ?? [];
    const shot = renderShot(path);
    // Each not picked with its own edit and the photo's crop (`settings`), as before Both.
    const own = (name: string): RenderSettings => {
      const s = snapshotOf(tifLayerPath(path, name));
      return engineSettingsFrom(
        { ...defaultsFor(path), ...shot, ...s.edits } as Adjustments,
        Boolean(shot),
        s.profile ?? startProfileRef.current,
        s.mixer ?? DEFAULT_MIXER,
        s.curves ?? DEFAULT_CURVES,
        s.grade ?? DEFAULT_GRADE,
        settings.crop as Crop,
        s.removals ?? NO_REMOVALS,
        s.gradients ?? NO_GRADIENTS,
        s.creative ?? DEFAULT_CREATIVE,
      );
    };
    const out: LayerRender[] = layers.map((l) => ({
      name: l.name,
      blend: l.blend,
      visible: !off.includes(l.name),
      settings: l.name === sel ? settings : own(l.name),
    }));
    // Both, on top: sent while it's picked or has an edit of its own (otherwise the layers alone are
    // the same picture, and stay as fast as before). Named by the layers' edits, so the engine keeps
    // its picture of them put together until one of them changes.
    const bothSnap = sel === TIF_BOTH ? snapshotOf(path) : snapshotOf(tifLayerPath(path, TIF_BOTH));
    if (sel === TIF_BOTH || bothHasEdit(bothSnap)) {
      out.push({
        name: `${TIF_BOTH}#${hashText(JSON.stringify(out))}`,
        blend: "adjust",
        visible: !off.includes(TIF_BOTH),
        settings: sel === TIF_BOTH ? settings : own(TIF_BOTH),
      });
    }
    return out;
  };
  const tifLayerRendersRef = useRef(tifLayerRenders);
  tifLayerRendersRef.current = tifLayerRenders;
  toolPathRef.current = (path: string) => {
    if (!shownOnlyInAstro(homeMode, "tifLayers") || !tifLayersByPath[path]) return path;
    const sel = tifLayerSel[path] ?? tifLayersByPath[path]![0].name;
    if (sel !== TIF_BOTH) return tifLayerPath(path, sel);
    const list = tifLayerRenders(path, engineSettingsRef.current);
    const top = list?.[list.length - 1];
    return top?.blend === "adjust" ? tifLayerPath(path, top.name) : path;
  };
  const engineSettingsRef = useRef(engineSettings);
  engineSettingsRef.current = engineSettings;
  engineKeyRef.current = engineKey;

  // Retouch works on the photo as graded here (like Lightroom's Edit in
  // Photoshop): on its tab the current photo is rendered full size, 16-bit,
  // grade and crop included, to a TIFF it opens. Only when the grade changed.
  // Only for photos Retouch asks for (its "3, 2, 1" ran out or an edit
  // began): browsing in Retouch shows Edit's preview and never waits.
  const [handoff, setHandoff] = useState<{ path: string; key: string; tif: string } | null>(null);
  const [handoffBusy, setHandoffBusy] = useState(false);
  const [handoffWanted, setHandoffWanted] = useState<Set<string>>(new Set());
  const handoffWaiters = useRef(new Map<string, { resolve: (tif: string) => void; reject: (e: Error) => void }[]>());
  const requestHandoff = useCallback((source: string) => {
    return new Promise<string>((resolve, reject) => {
      const list = handoffWaiters.current.get(source) ?? [];
      handoffWaiters.current.set(source, [...list, { resolve, reject }]);
      setCurrentPath(source);
      setHandoffWanted((prev) => (prev.has(source) ? prev : new Set(prev).add(source)));
    });
  }, []);
  useEffect(() => {
    if (!handoff) return;
    const waiting = handoffWaiters.current.get(handoff.path);
    if (!waiting) return;
    handoffWaiters.current.delete(handoff.path);
    for (const w of waiting) w.resolve(handoff.tif);
  }, [handoff]);
  // Leaving Retouch: a photo it's still waiting for is only prepared in Retouch, so it's cancelled
  // ("left-retouch", which Retouch takes quietly) - else Retouch's request waits, and its hand-back
  // of the edited photos (which waits for that request) never starts.
  useEffect(() => {
    if (mode === "retouch" || handoffWaiters.current.size === 0) return;
    const waiting = [...handoffWaiters.current.values()].flat();
    handoffWaiters.current.clear();
    setHandoffWanted(new Set());
    for (const w of waiting) w.reject(new Error("left-retouch"));
  }, [mode]);
  useEffect(() => {
    if (mode !== "retouch" || !currentPath || !engineReady || !handoffWanted.has(currentPath)) return;
    if (handoff?.path === currentPath && handoff.key === engineKey) {
      // Already prepared with this grade: anyone waiting has it now.
      const waiting = handoffWaiters.current.get(currentPath);
      if (waiting) {
        handoffWaiters.current.delete(currentPath);
        for (const w of waiting) w.resolve(handoff.tif);
      }
      return;
    }
    let cancelled = false;
    setHandoffBusy(true);
    renderHandoff(currentPath, engineSettings, engineKey)
      .then((tif) => !cancelled && setHandoff({ path: currentPath, key: engineKey, tif }))
      .catch((e) => !cancelled && setError(`Couldn't prepare the photo for Retouch: ${e}`))
      .finally(() => !cancelled && setHandoffBusy(false));
    return () => {
      cancelled = true;
    };
    // engineSettings follows engineKey.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode, currentPath, engineKey, engineReady, handoffWanted]);
  // Back in Edit from Cull: the same view (All / Rated / Unrated) as Cull
  // had, with the stars and picks given there read in.
  const lastMode = useRef(mode);
  useEffect(() => {
    const from = lastMode.current;
    lastMode.current = mode;
    if (mode !== "edit" || from !== "cull" || !folder) return;
    void (async () => {
      const paths = allPhotosRef.current.map((p) => p.path);
      if (!paths.length) return;
      const flags = await readFlags(paths).catch(() => []);
      setPhotosByPath((prev) => {
        const next = { ...prev };
        for (const [p, rating, pick, label] of flags) if (next[p]) next[p] = { ...next[p], rating, pick, label };
        return next;
      });
    })();
    // loadFolder and photosRef are stable enough here; only a change of tab matters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode]);

  // All / Rated / Unrated for the open shoot, once Organise has sorted it.
  const [folderViewsState, setFolderViewsState] = useState<FolderViews | null>(null);
  useEffect(() => {
    let cancelled = false;
    if (!folder) setFolderViewsState(null);
    else void folderViews(folder).then((v) => !cancelled && setFolderViewsState(v)).catch(() => !cancelled && setFolderViewsState(null));
    return () => {
      cancelled = true;
    };
  }, [folder, mode]);

  // The noise model loads in the background the first time Edit is open
  // with a folder, so the first photo with Noise on doesn't wait for it
  // (most get Noise from Lightroom edits, presets or styles, not the panel).
  const denoiseWarmed = useRef(false);
  useEffect(() => {
    if (mode !== "edit" || !folder || denoiseWarmed.current) return;
    denoiseWarmed.current = true;
    void warmDenoise().catch(() => {});
    // Lite's Remove models too (LaMa takes about 5 s to load), so the first Remove is ready.
    void warmLite().catch(() => {});
  }, [mode, folder]);

  // Leaving Edit ends cropping, so the hand-off is cut as the crop says.
  useEffect(() => {
    if (mode !== "edit") {
      setCropping(false);
      setRemoving(false);
    }
  }, [mode]);

  // Remove: what's in the box goes (FLUX.2 Klein), as a removal added to the
  // photo's edit (one undo step). The photo it was asked for gets it, even if
  // the user has moved on.
  // The last removal, for Try again: the same request with the next seed
  // (the model's next version), replacing it in place.
  const [lastRemove, setLastRemove] = useState<{ path: string; file: string; seed: number; run: (seed: number) => Promise<Removal> } | null>(null);
  // GPU (Smarter) found too little free graphics memory: the removal it was asked for, to run again
  // on the CPU or anyway (21 Dec). Other programs are never named here (no product names in the app).
  const [gpuLow, setGpuLow] = useState<{
    needMb: number;
    freeMb: number;
    totalMb: number;
    path: string;
    run: (seed: number) => Promise<Removal>;
    seed: number;
    replace?: string;
  } | null>(null);
  const runRemove = useCallback(
    async (path: string, run: (seed: number) => Promise<Removal>, seed = 0, replace?: string) => {
      setGpuLow(null);
      setRemoveBusy(true);
      try {
        const r = await run(seed);
        record(path, null);
        setRemovalsByPath((prev) => {
          const list = prev[path] ?? [];
          const at = replace ? list.findIndex((x) => !isPatch(x) && x.file === replace) : -1;
          return { ...prev, [path]: at >= 0 ? list.map((x, i) => (i === at ? r : x)) : [...list, r] };
        });
        setLastRemove({ path, file: r.file, seed, run });
      } catch (e) {
        // Not enough free graphics memory for GPU (Smarter): asked instead of failing (vram.rs).
        const low = gpuMemoryLow(e);
        if (low) setGpuLow({ ...low, path, run, seed, replace });
        else setError(`Remove failed: ${e}`);
      } finally {
        setRemoveBusy(false);
        // GPU (Smarter) may now be on the graphics card: the Remove bar's "GPU OFF".
        void removalModes()
          .then(setRemoveModes)
          .catch(() => undefined);
      }
    },
    [record],
  );
  const removeArea = useCallback(
    async (area: [number, number, number, number], what: string, outline?: string) => {
      const path = currentPath;
      if (path) await runRemove(path, (seed) => removeObject(path, area, what, outline, seed));
    },
    [currentPath, runRemove],
  );
  // Brush: remove the painted shape.
  const removePaintedShape = useCallback(
    async (painted: string, what: string) => {
      const path = currentPath;
      if (path) await runRemove(path, (seed) => removePainted(path, painted, what, seed));
    },
    [currentPath, runRemove],
  );
  const canRetry = Boolean(lastRemove && lastRemove.path === currentPath && removals.some((r) => !isPatch(r) && r.file === lastRemove.file));
  const retryRemove = useCallback(() => {
    if (lastRemove && canRetry) void runRemove(lastRemove.path, lastRemove.run, lastRemove.seed + 1, lastRemove.file);
  }, [lastRemove, canRetry, runRemove]);
  // Several found objects, one after another (one undo step each).
  const removeAllFound = useCallback(
    async (found: Outline[], what: string) => {
      for (const f of found) await removeArea(f.area, what, f.outline);
    },
    [removeArea],
  );
  const [canFind, setCanFind] = useState(false);
  // Full / Lite: which removers are installed and which is in use.
  const [removeModes, setRemoveModes] = useState<RemovalModes | null>(null);
  const refreshRemover = useCallback(() => {
    canFindObjects()
      .then(setCanFind)
      .catch(() => setCanFind(false));
    removalModes()
      .then(setRemoveModes)
      .catch(() => setRemoveModes(null));
  }, []);
  useEffect(refreshRemover, [refreshRemover]);
  // Switching to Retouch frees GPU (Smarter) Remove's memory for Retouch (Chris, 27 Nov); the
  // Remove bar's "GPU OFF" then goes, and the next removal in Edit loads the model again.
  useEffect(() => {
    if (mode !== "retouch") return;
    void freeRemoveGpu()
      .then(() => removalModes())
      .then(setRemoveModes)
      .catch(() => undefined);
  }, [mode]);
  const chooseRemover = useCallback(
    (mode: RemovalMode) => {
      void setRemovalMode(mode)
        .then(refreshRemover)
        .catch(() => undefined);
    },
    [refreshRemover],
  );
  // The Remove models live on the GPU only while the tool is open (they go
  // shortly after it closes).
  useEffect(() => {
    void removalHold(removing).catch(() => undefined);
    // Creative may have taken GPU (Smarter) off the graphics card meanwhile: the bar's "GPU OFF" follows.
    if (removing)
      void removalModes()
        .then(setRemoveModes)
        .catch(() => undefined);
  }, [removing]);
  // Remove open: SAM 3 analyses the photo in the background, so a box drawn
  // on it is outlined almost at once.
  useEffect(() => {
    if (removing && canFind && currentPath) void prepareFind(currentPath).catch(() => undefined);
  }, [removing, canFind, currentPath, removeModes?.mode]);
  const findInPhoto = useCallback(
    (words: string, area?: [number, number, number, number]) => (currentPath ? findObjects(currentPath, words, area) : Promise.resolve([])),
    [currentPath],
  );
  // Remove's "Undo all": its removals only (the patches stay).
  // One removal undone from its pin on the photo (the others stay).
  const undoRemoval = useCallback(
    (file: string) => {
      if (!currentPath) return;
      record(currentPath, null);
      setRemovalsByPath((prev) => {
        const left = (prev[currentPath] ?? []).filter((x) => isPatch(x) || x.file !== file);
        return withEntry(prev, currentPath, left.length ? left : undefined);
      });
    },
    [currentPath, record],
  );
  const clearRemovals = useCallback(() => {
    if (!currentPath) return;
    record(currentPath, null);
    setRemovalsByPath((prev) => {
      const kept = (prev[currentPath] ?? []).filter(isPatch);
      return withEntry(prev, currentPath, kept.length ? kept : undefined);
    });
  }, [currentPath, record]);

  // Patch (PatchOverlay, patch.rs): Heal or Clone, the photo's patches in its removals list.
  const [patchMode, setPatchMode] = useState<Patch["mode"]>("heal");
  useEffect(() => {
    if (removing || gradientTool || cropping || mode !== "edit") setPatchTool(false);
  }, [removing, gradientTool, cropping, mode]);
  // The Bokeh brush belongs to Creative's Edit view: anything else taking the photo closes it.
  useEffect(() => {
    if (removing || gradientTool || patchTool || cropping || mode !== "edit" || panelMode !== "creative" || libraryView) setBokehBrush(false);
  }, [removing, gradientTool, patchTool, cropping, mode, panelMode, libraryView]);
  useEffect(() => setBokehBrush(false), [currentPath]);
  const patchList = useMemo(
    () => removals.flatMap((s, index) => (isPatch(s) ? [{ index, patch: s }] : [])),
    [removals],
  );
  const changeSpots = useCallback(
    (change: (list: Spot[]) => Spot[], key: string | null = null) => {
      if (!currentPath) return;
      record(currentPath, key);
      setRemovalsByPath((prev) => {
        const list = change(prev[currentPath] ?? []);
        return withEntry(prev, currentPath, list.length ? list : undefined);
      });
    },
    [currentPath, record],
  );
  const toggleRemoving = useCallback(async () => {
    if (removing) {
      setRemoving(false);
      return;
    }
    if (removeOff || hiddenIn(homeMode, "remove")) return;
    if (!(await removalAvailable().catch(() => false))) {
      setError("Object removal isn't set up on this computer yet (it needs the Lite models, LaMa and MobileSAM, or FLUX.2 Klein in the models folder).");
      return;
    }
    // One tool at a time: Remove closes Crop and the masks (Patch and the Bokeh brush close
    // themselves when Remove opens), as the other tools' buttons already do (Chris, 29 Nov).
    setCropping(false);
    setGradientTool(false);
    setRemoving(true);
  }, [removing, homeMode, removeOff]);
  const removeByWords = useCallback(async () => {
    if (removeOff || hiddenIn(homeMode, "remove")) return;
    if (!(await removalAvailable().catch(() => false))) {
      setError("Object removal isn't set up on this computer yet (it needs the Lite models, LaMa and MobileSAM, or FLUX.2 Klein in the models folder).");
      return;
    }
    setCropping(false);
    setGradientTool(false);
    setRemoveWhole((n) => n + 1);
    setRemoving(true);
  }, [homeMode, removeOff]);
  // Astro hides Remove (ASTRO_HIDES), Creative greys it out: one left open when switching there closes.
  // A removal already running finishes and lands on its photo, as when Remove is closed by hand.
  useEffect(() => {
    if (removing && (removeOff || hiddenIn(homeMode, "remove"))) setRemoving(false);
  }, [homeMode, removing, removeOff]);
  // A slider being moved (held key or pointer on the panel): renders are
  // real but from a half-size copy (fast), and not kept; the full preview
  // renders when it stops. No quick approximations are shown in between.
  const interacting = held !== null || adjusting;
  // The alignment grid over the photo while a Keystone slider moves (dragged, or its key held).
  const keystoneGrid =
    (adjusting && adjustingGroup === "Keystone") || (held !== null && ["rotate", "vertical", "horizontal", "scale"].includes(held.sliderId));
  const interactingRef = useRef(interacting);
  interactingRef.current = interacting;
  // The Depth Scope made ready ahead while the Creative panels are on screen (Chris, 29 Nov: it was
  // slow to load on every photo): the open photo's depth and cloud first, then the next and the
  // previous photo's, one at a time, at background priority (find_depth runs on the background
  // pool), never while a slider moves, and only after the photo has been on screen a moment, so
  // stepping quickly through a folder doesn't start a model run for every photo passed. Each depth
  // is kept in the folder's cache, so it is found once per photo; at most three clouds are kept.
  useEffect(() => {
    if (!creativeShown || !currentPath) return;
    let cancelled = false;
    const idle = async () => {
      while (interactingRef.current && !cancelled) await new Promise((r) => setTimeout(r, 200));
    };
    const ready = async (path: string) => {
      await idle();
      if (cancelled) return;
      const found = await findDepth(path).catch(() => false);
      await idle();
      if (cancelled || !found) return;
      await Promise.all([scopeCloud(path).catch(() => null), scopeInfo(path).catch(() => null)]);
    };
    const timer = window.setTimeout(async () => {
      await ready(currentPath);
      const list = photosRef.current;
      const i = list.findIndex((p) => p.path === currentPath);
      for (const n of [list[i + 1], list[i - 1]]) {
        if (cancelled || !n) continue;
        await ready(n.path);
      }
    }, 700);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [creativeShown, currentPath]);
  // Creative's depth models leave the graphics card 20 s after its panels close (Chris, 24 Dec; depthhold.rs).
  useEffect(() => {
    void creativeGpuHold(creativeShown).catch(() => undefined);
  }, [creativeShown]);
  // Zoomed in on full-resolution detail: the preview is hidden under it, so
  // while a slider moves only the detail renders (it would compete for the CPU).
  const detailActive = useRef(false);
  // The size of the renders while a slider moves at Fit (of the 2400 px preview).
  const fitDragScale = useRef(new DragScale(0.6, 0.25));
  const onDetailActive = useCallback((active: boolean) => {
    detailActive.current = active;
  }, []);
  // `exactAfter`: a quick render first, then the exact one (a one-off change on a photo already shown).
  const renderState = useRef<{ busy: boolean; wanted: { path: string; settings: RenderSettings; key: string; interactive: boolean; exactAfter?: boolean } | null }>({
    busy: false,
    wanted: null,
  });
  const wasInteracting = useRef(false);
  useEffect(() => {
    // A slider just let go (its quick frames came already: straight to the exact render).
    const justReleased = wasInteracting.current && !interacting;
    wasInteracting.current = interacting;
    if (!engineReady || !currentPath || editLoadedPath !== currentPath) return;
    // Already made, with this very edit (the cache, or the folder's cache on disk): nothing to render.
    // Shown as that picture, not just un-muted: an older render (the photo before its saved edit
    // loaded) may be up instead.
    const cachedHere = previewCache.current.get(currentPath);
    // Compared by its values once settled (sameEdit reads both edits); while a slider moves, by its text.
    if (cachedHere && (cachedHere.key === engineKey || (!interacting && sameEdit(cachedHere.key, engineKey)))) {
      // From here on under the edit's text as it's now written, so the checks above and below are quick.
      cachedHere.key = engineKey;
      setPreview((prev) =>
        prev && prev.path === currentPath && (prev.pending || prev.imageBase64 !== cachedHere.image.imageBase64)
          ? { ...cachedHere.image, pending: false }
          : prev,
      );
      markReady([currentPath], true);
      return;
    }
    markReady([currentPath], false);
    const state = renderState.current;
    // A one-off change (a patch, a button, a preset) on a photo already on screen: a quick render
    // first, reusing its last Texture / Clarity / Dehaze measures as a slider drag does (a fraction of
    // a second rather than the seconds those take), then the exact one. Not just after a slider is
    // let go (its quick frames came already) nor for a photo just opened.
    const shownHere = preview?.path === currentPath && preview.source === "engine";
    const oneOff = !interacting && !justReleased && shownHere;
    state.wanted = {
      path: currentPath,
      settings: engineSettings,
      // The render key (the edit, plus whether its depth was found yet).
      key: engineKey,
      interactive: interacting || oneOff,
      exactAfter: oneOff,
    };
    if (state.busy) return;
    const pump = async () => {
      state.busy = true;
      while (state.wanted) {
        const job = state.wanted;
        state.wanted = null;
        // The exact render after a quick one, unless something newer came meanwhile.
        const exact = job.exactAfter ? { ...job, interactive: false, exactAfter: false } : null;
        if (job.interactive && detailActive.current) {
          if (exact && !state.wanted) state.wanted = exact;
          continue;
        }
        try {
          const key = job.key;
          // The folder's cache keys a picture by its edit alone (the engine doesn't keep one made
          // without its depth).
          const diskKey = JSON.stringify(job.settings);
          // While dragging: a smaller render (soft while it moves, sharp the
          // moment it stops: Chris's choice), at the size the drag settles on
          // (100/80/60/40/20%: dropping a level when frames are too slow; DragScale).
          const shownLong = Math.round(2400 * fitDragScale.current.scale);
          const started = performance.now();
          // Astro's layered TIFF: its layers, each with its own edit, put together (not kept on disk).
          const layers = tifLayerRendersRef.current(job.path, job.settings);
          const p = layers
            ? await renderLayers(job.path, layers, job.interactive, shownLong)
            : await renderPreview(job.path, job.settings, job.interactive ? undefined : diskKey, job.interactive, shownLong);
          if (job.interactive) fitDragScale.current.frame(performance.now() - started);
          else fitDragScale.current.end();
          // Superseded while it rendered: the edit changed to one whose picture is already made (the
          // photo's saved edit loaded during its first, unedited render, 24 Oct). That picture stays;
          // this one would replace it, and nothing would render again.
          const cachedNow = previewCache.current.get(job.path);
          if (key !== engineKeyRef.current && cachedNow?.key === engineKeyRef.current) continue;
          const image: ViewerImage = {
            ...p,
            source: "engine",
            pending: false,
            interactive: job.interactive,
            uncropped: isNoCrop(job.settings.crop as Crop),
          };
          // A half-size render while a slider moves isn't kept: the full one replaces it.
          if (!job.interactive) {
            rememberPreview(job.path, key, image);
            markReady([job.path], true);
            thumbFromRender(job.path, p.imageBase64);
          }
          // Ignore results for a photo the user has already left.
          setPreview((prev) => (prev && prev.path === p.path ? image : prev));
        } catch (e) {
          // The engine gave it up because another photo was opened before its turn to develop
          // (commands.rs MOVED_ON): nothing failed.
          if (!String(e).includes("moved on to another photo")) setError(`Render failed: ${e}`);
        }
        if (exact && !state.wanted) state.wanted = exact;
      }
      state.busy = false;
    };
    void pump();
  }, [engineReady, currentPath, engineKey, interacting, editLoadedPath]);

  // The open photo's thumbnail (film strip, Library) follows its edits: from the settled render (not
  // while a slider moves), a moment after the last change, for a photo with an edit only (an unedited
  // one keeps the camera's picture, as it has after a reopen; one undone back to no edit gets its
  // plain render once). A reopen reads the same picture from the folder's cache (commands.rs, process_photo).
  const thumbTimers = useRef(new Map<string, number>());
  // Photos whose thumbnail was set from a render this session: one undone back to no edit is set
  // once more (to its plain render), so it doesn't keep the edited look.
  const liveThumbs = useRef(new Set<string>());
  const snapshotOfRef = useRef(snapshotOf);
  snapshotOfRef.current = snapshotOf;
  // For the neighbours' renders made ahead (an effect above this).
  thumbFromRenderRef.current = (path, image) => thumbFromRender(path, image);
  const thumbFromRender = useCallback((path: string, image: string) => {
    const timers = thumbTimers.current;
    window.clearTimeout(timers.get(path));
    timers.set(
      path,
      window.setTimeout(() => {
        timers.delete(path);
        const edited = Object.values(snapshotOfRef.current(path)).some(
          (v) => v !== undefined && !(Array.isArray(v) && v.length === 0) && !(typeof v === "object" && !Array.isArray(v) && Object.keys(v).length === 0),
        );
        if (!edited && !liveThumbs.current.has(path)) return;
        if (edited) liveThumbs.current.add(path);
        else liveThumbs.current.delete(path);
        const img = new Image();
        img.onload = () => {
          const k = Math.min(1, 480 / Math.max(img.naturalWidth, img.naturalHeight));
          const c = document.createElement("canvas");
          c.width = Math.round(img.naturalWidth * k);
          c.height = Math.round(img.naturalHeight * k);
          c.getContext("2d")?.drawImage(img, 0, 0, c.width, c.height);
          const thumb = c.toDataURL("image/jpeg", 0.82);
          setPhotosByPath((prev) => (prev[path] ? { ...prev, [path]: { ...prev[path], thumbBase64: thumb } } : prev));
        };
        img.src = image;
      }, 700),
    );
  }, []);

  // The working folder, shared by Cull, Edit and Retouch: opened here, from
  // the Home prompt, or from inside Cull (which tells us through onFolderChange).
  const loadFolder = useCallback(async (picked: string, exact = false) => {
    const scan = ++scanRef.current;
    // A shoot already organised by Cull opens at its "rated" folder in Edit
    // (in Cull, or chosen on the All / Rated / Unrated switch, the folder is kept).
    const chosen = exact || modeRef.current === "cull" ? picked : ((await ratedSubfolder(picked).catch(() => null)) ?? picked);
    if (scan !== scanRef.current) return;
    setHome(false);
    setFolder(chosen);
    setFolderSuffix(memorySuffix.current);
    const which = memorySuffix.current === ASTRO_SUFFIX ? "astro" : memorySuffix.current === TIMELAPSE_SUFFIX ? "timelapse" : "photography";
    setLastFolders((l) => (l[which] === chosen ? l : { ...l, [which]: chosen }));
    try {
      localStorage.setItem(LAST_FOLDER_KEY + memorySuffix.current, chosen);
    } catch {
      // Not fatal: the home screen just won't offer to resume.
    }
    setStripFilter(NO_STRIP_FILTER);
    setPhotosByPath({});
    // The last folder's read is over: its "all read" mustn't stand for this one. With it left, a photo to
    // open once read (resumePhoto: the new render on the way to Edit) was given up at once as "gone", and the
    // folder's first photo, an older render, opened instead (Chris, 9 Dec).
    setProgress(null);
    setCurrentPath(null);
    setPreview(null);
    previewCache.current.clear();
    setEdits({});
    setAsShot({});
    setCurvesByPath({});
    setGradeByPath({});
    setMixerByPath({});
    setProfileByPath({});
    setCropByPath({});
    setRemovalsByPath({});
    setGradientsByPath({});
    setCreativeByPath({});
    setCropping(false);
    setRemoving(false);
    setGradientTool(false);
    setError(null);
    setNotice(null);
    lightroomChecked.current.clear();
    editLoads.current.clear();
    setEditLoadedPath(null);
    setSelection(new Set());
    setReady(new Set());
    sidecarWritten.current.clear();
    sidecarOrigin.current.clear();
    try {
      const failed = await scanFolder(chosen, scan);
      if (scan !== scanRef.current) return;
      if (failed.length > 0)
        setError(
          `${failed.length} file${failed.length === 1 ? "" : "s"} couldn't be read: ${failed.slice(0, 3).map((f) => f.split(/[\\/]/).pop()).join(", ")}${failed.length > 3 ? "…" : ""}.`,
        );
    } catch (e) {
      if (scan === scanRef.current) setError(`Couldn't open folder: ${e}`);
    }
  }, []);

  // The x on the loading bar: the read stops, the photos read so far stay.
  const cancelFolderRead = useCallback(() => {
    scanRef.current++;
    setProgress(null);
    void cancelScan();
  }, []);

  const openFolder = useCallback(async () => {
    const chosen = await open({ directory: true, multiple: false });
    if (typeof chosen === "string") await loadFolder(chosen);
    // Cancelled on astro's empty Edit / Stretch ("> open working folder"): back to the astro home menu.
    else backHomeIfEmpty();
  }, [loadFolder, backHomeIfEmpty]);

  // The home screen's mode row. Switching set keeps the tab chosen in step:
  // Astro has no Cull or Retouch, Photography no Stack or Stretch.
  // Timelapse asks for its testing code first (Chris, 16 Dec); remembered on this computer once right: in the
  // app's data folder (`timelapse-access`, shared by dev, dev:fast and installed builds), mirrored here.
  const [timelapseGate, setTimelapseGate] = useState(false);
  useEffect(() => {
    void timelapseAccess()
      .then((ok) => {
        if (!ok) return;
        try {
          localStorage.setItem(TIMELAPSE_ACCESS_KEY, "1");
        } catch {
          // No storage: the file still answers.
        }
      })
      .catch(() => undefined);
  }, []);
  const timelapseUnlocked = () => {
    try {
      return localStorage.getItem(TIMELAPSE_ACCESS_KEY) === "1";
    } catch {
      return false;
    }
  };
  const setHomeMode = useCallback((m: HomeMode) => {
    if (m === "timelapse" && !timelapseUnlocked()) {
      setTimelapseGate(true);
      return;
    }
    setHomeModeRaw(m);
    try {
      localStorage.setItem(HOME_MODE_KEY, m);
    } catch {
      // No storage: it opens in Photography next time.
    }
    // Another mode's folder open: the home screen stays up, even if that folder is still being read (its first
    // photo would otherwise open in this mode).
    if (openFolderSuffix.current !== null && openFolderSuffix.current !== suffixOf(m)) setHome(true);
    // Into Astro: its home screen until a tab is picked there.
    if (m === "astro") setModePicked(false);
    // Timelapse's Ramp group exists only there: never left selected in another mode.
    if (m !== "timelapse") setSelectedPanel((p) => (p === "Ramp" ? null : p));
    setMode((cur) => {
      if (m === "astro") return cur === "cull" || cur === "retouch" ? "edit" : cur;
      // Timelapse has Edit only (no Cull, Retouch, Stack or Stretch).
      if (m === "timelapse") return "edit";
      return cur === "stack" || cur === "stretch" ? "edit" : cur;
    });
  }, []);
  // Tunnel / tab bar → Stretch: the Working file, picked BEFORE Stretch is switched to (Chris, 16 Dec: a cancel goes
  // back to where it came from, never to an empty Stretch), then opened once Stretch is on screen.
  const askStretchFile = useRef<string | null>(null);
  // Bumped on each ask, so the picker opens even when Stretch was already the tab (back from Home / the tunnel:
  // the mode doesn't change then, and the ask was lost; Chris, 10 Dec).
  const [askStretchTick, setAskStretchTick] = useState(0);
  const enterStretchRef = useRef<(picked: string) => void>(() => undefined);
  /** No folder and no photo open; a folder still being read is dropped. */
  const closeFolder = useCallback(() => {
    scanRef.current++;
    setFolder(null);
    setPhotosByPath({});
    setCurrentPath(null);
    setPreview(null);
    setSelection(new Set());
    setProgress(null);
    setResumePhoto(null);
  }, []);
  const openAstro = useCallback(
    (tab: AstroTab) => {
      if (tab === "stretch") {
        void (async () => {
          const picked = await open({ multiple: false, filters: [{ name: STRETCH_FILE_FILTER, extensions: STRETCH_FILE_EXTENSIONS }] });
          // Cancelled: nothing has changed, so the home menu (or the tab it came from) is still on screen.
          if (typeof picked !== "string") return;
          enterStretchRef.current(picked);
        })();
        return;
      }
      // Another mode's folder is never taken along: Stack, then the Edit tab, would show photography's photo.
      if (openFolderSuffix.current !== null && openFolderSuffix.current !== memorySuffix.current) closeFolder();
      setHome(false);
      // Stack and Stretch from the tunnel menu start as a clean slate (Chris, 10 Dec: "stretch can always be
      // a clean slate", "stack can be a clean slate too, only edit gets the memory"): no folder, no picture,
      // every setting back to its default. A stack opened later still brings back its own saved settings.
      if (tab === "stack") {
        setStackSession(NEW_STACK);
        setStackResult(null);
      }
      // Edit opens as the Edit tab, photo or not (with none, its viewer offers to open a folder).
      pickMode(tab);
    },
    [pickMode, setStackSession, closeFolder],
  );
  // Into Stretch on a picked Working file: the clean slate, then the file opened once Stretch is the tab.
  const enterStretch = (picked: string) => {
    setHome(false);
    closeFolder();
    setStretchSource(null);
    setNbMerged(null);
    setStretchView(null);
    stretchLoaded.current = null;
    setStretch({ ...STRETCH_NEUTRALS });
    setStretchChoices({ ...STRETCH_CHOICES, ...lastRcTools() });
    setStretchPreset("linked");
    // The picked file (Chris, 10 Dec: a file picker, no folder) opens once Stretch is on screen.
    askStretchFile.current = picked;
    setAskStretchTick((t) => t + 1);
    pickMode("stretch");
  };
  enterStretchRef.current = enterStretch;
  const chooseEdit = useCallback(() => pickMode("edit"), [pickMode]);
  // Astro's "> edit" → open a folder: Edit is the tab only once a folder is picked. Before, Edit was chosen
  // first, so cancelling the picker left the empty Edit tab's lone "> open working folder" on screen instead of
  // the astro home menu (Chris, 16 Dec). Photography's own folder choices still use openFolder.
  const editFolder = useCallback(async () => {
    const chosen = await open({ directory: true, multiple: false });
    if (typeof chosen !== "string") return;
    pickMode("edit");
    await loadFolder(chosen);
  }, [pickMode, loadFolder]);
  // On to Edit: the whole stack rendered through Stretch, saved over it (16-bit TIFF, + FITS if
  // ticked), then that folder opened in Edit at it (decided 26 Nov; Chris, 1 Dec).
  const stretchToEdit = useCallback(async () => {
    if (!stretchPath) {
      openAstro("edit");
      return;
    }
    setStretchRendering(true);
    try {
      // The 32-bit FITS is always kept (Chris, 1 and 3 Dec): every render can be stretched again from it.
      // Preview is for the screen: the file always has its stars (Chris, 9 Dec).
      const r = await astroStretchRender(stretchPath, stretchParams(stretch, { ...stretchChoicesHere, starsHidden: false, quarter: turnOf(stretchChoices.quarter) }, stretchPreset, haFound, nbSet, linesFound, dualBandHere, stretchPath, shoFileHere, seestarHere));
      markRendered(r.tif, r.fits);
      markRenderedTurn(r.tif, turnOf(stretchChoices.quarter));
      // The last Stretch picture stays on screen while the render's folder opens (it clears the open photo
      // first: the tunnel flashed up, Chris 9 Dec), until the TIFF is open in Edit.
      setHandover({ photo: currentPhoto, preview: viewerPreview, until: r.tif });
      setStretchSource(null);
      const dir = r.tif.replace(/[\\/][^\\/]*$/, "");
      setResumePhoto(r.tif);
      await loadFolder(dir, true);
      openAstro("edit");
      const name = (p: string) => p.split(/[\\/]/).pop();
      setNotice(
        [`Saved ${name(r.tif)} (32-bit, Nebula and Stars layers)`, r.fits ? `32-bit data kept in ${name(r.fits)}` : null]
          .filter(Boolean)
          .join(", "),
      );
    } catch (e) {
      setError(`Stretch: ${e}`);
    } finally {
      setStretchRendering(false);
    }
  }, [stretchPath, stretch, stretchChoices, stretchChoicesHere, stretchPreset, loadFolder, openAstro, haFound, nbSet, linesFound, dualBandHere, shoFileHere, seestarHere, markRendered, markRenderedTurn, currentPhoto, viewerPreview]);
  // Stretch's Working file (Chris, 1 Dec; 10 Dec: FITS or a 16 / 32-bit TIFF, and partners offered): its folder is
  // read for the picture (the strip shows only this file), Stretch working on the file itself.
  const openStretchOn = useCallback(
    async (main: string, opts?: { type?: ColourType; haPath?: string | null; source?: string | null }) => {
      const dir = main.replace(/[\\/][^\\/]*$/, "");
      setResumePhoto(main);
      await loadFolder(dir, true);
      setStretchSource(opts?.source ?? null);
      setStretchChoices((c) => ({ ...c, ...(opts?.type ? { colourType: opts.type } : {}), ...(opts?.haPath ? { addHa: true, haPath: opts.haPath } : {}) }));
      const name = (p: string) => p.split(/[\\/]/).pop();
      setNotice(opts?.haPath ? `Stretching ${name(main)} with its Ha stack, ${name(opts.haPath)}` : `Stretching ${name(main)}`);
    },
    [loadFolder],
  );
  // A TIFF has no header to tell its type from (Chris, 10 Dec): asked, Broadband | HO | SHO (an SHO already mapped).
  const [tiffAsk, setTiffAsk] = useState<string | null>(null);
  // Combine (Import and merge), empty when opened by hand, or with the stack's partners from the same Stack run
  // filled in (Chris, 10 Dec), `single` being the file opened (cancel stretches it on its own).
  const [mergeAsk, setMergeAsk] = useState<{ rows: MergeRow[]; single: string | null; align?: boolean } | null>(null);
  // Other stacks in the opened stack's folder (Chris, 10 Dec: "if there was more than 1 stack in a folder from a
  // previous session it would ask to include and then the combine menu would come up to make sure they're on the
  // correct mode"): asked first; on yes Combine comes up with every file and its guessed type, to check.
  const [includeAsk, setIncludeAsk] = useState<{ path: string; others: { path: string; kind: MergeRow["kind"] }[]; single: string | null } | null>(null);
  /** The other stacks beside `path`, each with its guessed type. */
  const folderStacks = useCallback(async (path: string) => {
    const others = await astroFolderStacks(path).catch(() => [] as { path: string; kind: string | null }[]);
    // TIFFs from other stackers are paused (Chris, 12 Dec): only FITS stacks offered (Stack saves FITS).
    return others.filter((o) => STRETCH_TAKES_OUTSIDE_TIFFS || !isTiffPath(o.path)).map((o) => ({ path: o.path, kind: (o.kind as MergeRow["kind"]) ?? null }));
  }, []);
  /** The include question answered yes: Combine with the opened stack first and the others, types filled in. */
  const includeStacks = useCallback(async (ask: { path: string; others: { path: string; kind: MergeRow["kind"] }[]; single: string | null }) => {
    const kind = ((await astroStackKind(ask.path).catch(() => null)) as MergeRow["kind"]) ?? null;
    setMergeAsk({ rows: [{ path: ask.path, kind }, ...ask.others], single: ask.single, align: true });
  }, []);
  /** A stack to stretch: asked about the other stacks in its folder when there are some, else straight in. */
  const offerStack = useCallback(
    async (path: string) => {
      const others = await folderStacks(path);
      if (others.length > 0) setIncludeAsk({ path, others, single: path });
      else await openStretchOn(path);
    },
    [folderStacks, openStretchOn],
  );
  useEffect(() => {
    if (mode !== "stretch" || !askStretchFile.current) return;
    const picked = askStretchFile.current;
    askStretchFile.current = null;
    void openStretchFileRef.current(picked);
  }, [mode, askStretchTick]);
  const openStretchFileRef = useRef<(given?: string) => Promise<void>>(async () => undefined);
  const openStretchFile = useCallback(async (given?: string) => {
    const picked = given ?? (await open({ multiple: false, filters: [{ name: STRETCH_FILE_FILTER, extensions: STRETCH_FILE_EXTENSIONS }] }));
    if (typeof picked !== "string") {
      backHomeIfEmpty();
      return;
    }
    if (isTiffPath(picked)) {
      // TIFFs from other stackers are paused (Chris, 12 Dec). One typed in by name anyway: a picture Stretch
      // finished (our layered TIFF) goes on as before (back to its FITS); any other TIFF is turned away.
      if (STRETCH_TAKES_OUTSIDE_TIFFS || (await astroTifLayers(picked).catch(() => null))) setTiffAsk(picked);
      else {
        setError(`Stretch: ${outsideTiffPaused(picked)}`);
        backHomeIfEmpty();
      }
    } else await offerStack(picked);
  }, [offerStack, backHomeIfEmpty]);
  openStretchFileRef.current = openStretchFile;
  // Import and merge's result: lined up by the stars first when the files came from elsewhere, then a mono set
  // (with its broadband stack), or a broadband stack with its Ha.
  const mergeStacks = useCallback(
    async (picked: MergeResult) => {
      setMergeAsk(null);
      const name = (p: string) => p.split(/[\\/]/).pop();
      let r = picked;
      // Dual-band colour stacks (Chris, 15 Dec): an HO alone opens as HO; HO + SO, lined up on the HO's grid, are
      // saved as one SHO file beside the HO (as a Draco lays it out) and opened as SHO. With a broadband stack (or
      // mono R, G and B) it's Broadband + HO, below.
      if (r.ho && !r.rgb && !(r.red && r.green && r.blue)) {
        if (!r.so) {
          await openStretchOn(r.ho, { type: "ho" });
          return;
        }
        let lined = [r.ho, r.so];
        if (r.align) {
          setNotice(`Lining up ${name(r.ho)} and ${name(r.so)} by their stars…`);
          try {
            lined = await astroAlignStacks(r.ho, [r.so]);
          } catch (e) {
            setError(`Import and merge: ${e}`);
            return;
          }
        }
        setNotice(`Putting ${name(r.ho)} and ${name(r.so)} together as SHO…`);
        let sho: string;
        try {
          sho = await astroCombineSho(lined[0], lined[1], r.ho);
        } catch (e) {
          setError(`Import and merge: ${e}`);
          return;
        }
        await openStretchOn(sho, { type: "sho" });
        return;
      }
      // Mono R, G and B (and L) stacks (Chris, 12 Dec): everything lined up on one grid first (L's, else R's), then
      // R, G and B (with L) put together into one colour stack beside the R stack, which from here on stands where
      // a broadband stack would. The lines (Ha, OIII, SII) go on as lined-up copies on the same grid.
      let linesMoved: Record<string, string> = {};
      if (r.red && r.green && r.blue) {
        const ref = r.lum ?? r.red;
        const all = [ref, ...[r.red, r.green, r.blue, r.ha, r.oiii, r.sii, r.ho].filter((p): p is string => Boolean(p) && p !== ref)];
        let lined = all;
        if (r.align) {
          setNotice(`Lining up ${all.map((p) => name(p)).join(", ")} by their stars…`);
          try {
            lined = await astroAlignStacks(ref, all.slice(1));
          } catch (e) {
            setError(`Import and merge: ${e}`);
            return;
          }
        }
        const on = (p: string | null) => (p ? lined[all.indexOf(p)] : null);
        setNotice(`Putting ${[r.lum, r.red, r.green, r.blue].filter(Boolean).map((p) => name(p!)).join(", ")} together…`);
        let rgb: string;
        try {
          rgb = await astroCombineRgb(on(r.red)!, on(r.green)!, on(r.blue)!, on(r.lum), r.red);
        } catch (e) {
          setError(`Import and merge: ${e}`);
          return;
        }
        if (!r.ha && !r.ho) {
          await openStretchOn(rgb, { type: "broadband" });
          return;
        }
        linesMoved = Object.fromEntries([r.ha, r.oiii, r.sii, r.ho].filter((p): p is string => Boolean(p)).map((p) => [p, on(p)!]));
        r = { ...r, rgb, red: null, green: null, blue: null, lum: null, align: false };
      }
      // Broadband + HO (Chris, 17 Dec): the broadband stack stays the base (its grid, its stars); the HO is lined up
      // onto it, split into its Ha and OIII (`astroSplitHo`), and they go in as a mono set's lines do (Natural, their
      // starlight out: `fromHo`). Opened on the broadband stack, typed Broadband.
      if (r.ho && r.rgb) {
        const ho = linesMoved[r.ho] ?? r.ho;
        let lined = [r.rgb, ho];
        if (r.align) {
          setNotice(`Lining up ${name(r.rgb)} and ${name(r.ho)} by their stars…`);
          try {
            lined = await astroAlignStacks(r.rgb, [ho]);
          } catch (e) {
            setError(`Import and merge: ${e}`);
            return;
          }
        }
        setNotice(`Splitting ${name(r.ho)} into its Ha and OIII…`);
        let split: Awaited<ReturnType<typeof astroSplitHo>>;
        try {
          split = await astroSplitHo(lined[1]);
        } catch (e) {
          setError(`Import and merge: ${e}`);
          return;
        }
        const base = lined[0];
        const ns: NarrowbandSet = { ha: split.ha, oiii: split.oiii, sii: null, rgb: base, imported: false, fromHo: r.ho, starless: split.starless, lineSpread: split.spread, grain: split.grain };
        // Its type is known (Broadband, picked here): no "what is this stack" question for the lined-up copy.
        typeAnswered.current.add(base);
        setNbMerged({ for: base, set: ns });
        await openStretchOn(r.rgb, { type: "broadband", source: r.align ? base : null });
        setNotice(`Combining ${name(r.rgb)} with ${name(r.ho)}'s Ha and OIII`);
        return;
      }
      // The grid everything goes onto: the Ha's for a set, the broadband stack's for broadband + Ha.
      const set = Boolean(r.ha && r.oiii);
      const ref = set ? r.ha! : r.rgb!;
      const others = (set ? [r.oiii, r.sii, r.rgb] : [r.ha]).filter((p): p is string => Boolean(p));
      // Lines already lined up with the R, G and B (above): their copies, as if lined up here.
      let lined: string[] = [ref, ...others].map((p) => linesMoved[p] ?? p);
      const moved = Object.keys(linesMoved).length > 0;
      if (r.align) {
        setNotice(`Lining up ${[ref, ...others].map((p) => name(p)).join(", ")} by their stars…`);
        try {
          lined = await astroAlignStacks(ref, others);
        } catch (e) {
          setError(`Import and merge: ${e}`);
          return;
        }
      }
      const at = (p: string | null) => (p ? lined[[ref, ...others].indexOf(p)] : null);
      if (set) {
        const ns: NarrowbandSet = { ha: at(r.ha)!, oiii: at(r.oiii)!, sii: at(r.sii), rgb: at(r.rgb), imported: false };
        setNbMerged({ for: ns.ha, set: ns });
        // The strip shows the Ha picked (its own folder); Stretch works on the set (lined-up copies if moved).
        await openStretchOn(r.ha!, { type: ns.sii ? "sho" : "ho", source: r.align || moved ? ns.ha : null });
        setNotice(`Combining ${[r.rgb, r.ha, r.oiii, r.sii].filter(Boolean).map((p) => name(p!)).join(", ")}`);
      } else {
        await openStretchOn(r.rgb!, { type: "broadband", haPath: at(r.ha), source: r.align ? lined[0] : null });
      }
    },
    [openStretchOn],
  );
  // Back to Stretch from Edit on a picture Stretch rendered: ask first (it's stretched already).
  const pickModeChecked = useCallback(
    (m: Mode) => {
      if (m === "stretch" && chosenMode === "edit" && currentPath && currentPath in rendered) {
        setStretchReturn({ tif: currentPath, fits: rendered[currentPath] });
        return;
      }
      // From Stretch to Stack: a new stack; the one being stretched keeps its 32-bit data as a FITS first.
      if (m === "stack" && chosenMode === "stretch" && stretchPath) {
        setStackAsk(stretchPath);
        return;
      }
      // Stack and Stretch always start as a clean slate (Chris, 10 Dec: "stretch can always be a clean slate",
      // "stack can be a clean slate too, only edit gets the memory"): from the tab bar as from the tunnel, Stretch
      // asking for its Working file. Stack's "on to Stretch" (the stack it made) and Back to Stretch on a rendered
      // picture (above) hand Stretch their file instead.
      if ((m === "stretch" || m === "stack") && m !== chosenMode) {
        openAstro(m);
        return;
      }
      pickMode(m);
    },
    [chosenMode, currentPath, rendered, pickMode, stretchSource, openAstro],
  );
  const homeModeState = useMemo<HomeModeState>(
    () => ({ homeMode, setHomeMode, openAstro, chooseEdit, editFolder }),
    [homeMode, setHomeMode, openAstro, chooseEdit, editFolder],
  );

  // Resume last session: the last working folder again, then the photo that was open
  // (each home mode its own: Astro's is the last astro folder).
  const lastFolder = homeMode === "astro" ? lastFolders.astro : homeMode === "timelapse" ? lastFolders.timelapse : lastFolders.photography;
  const resumeSession = useMemo(
    () =>
      lastFolder
        ? {
            name: lastFolder.split(/[\\/]/).filter(Boolean).pop() ?? lastFolder,
            run: () => {
              let photo: string | null = null;
              try {
                // Timelapse opens at its first frame (Chris, 16 Dec), as its home picture shows.
                photo = memorySuffix.current === TIMELAPSE_SUFFIX ? null : localStorage.getItem(LAST_PHOTO_KEY + memorySuffix.current);
              } catch {
                // No storage: the folder opens at its first photo.
              }
              setResumePhoto(photo);
              void loadFolder(lastFolder, true);
            },
          }
        : null,
    [lastFolder, loadFolder],
  );
  // Streaming has just stopped (TabletLink reloaded the window): straight back to the folder and
  // the photo the device had open, without the home screen's choice.
  useEffect(() => {
    let again = false;
    try {
      again = sessionStorage.getItem(RESUME_AFTER_STREAM) === "1";
      sessionStorage.removeItem(RESUME_AFTER_STREAM);
    } catch {
      // No storage: the home screen, as on any start.
    }
    if (again) resumeSession?.run();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // Stretch no longer remembers a folder (Chris, 10 Dec: "stretch can always be a clean slate"); the old
  // remembered one is dropped so nothing reopens it.
  useEffect(() => {
    try {
      localStorage.removeItem(STRETCH_FOLDER_KEY);
    } catch {
      // No storage: nothing to drop.
    }
  }, []);
  // Stack → Stretch: the path to switch over on once it's the open photo (or once the folder is read without it).
  const [stretchWhenOpen, setStretchWhenOpen] = useState<string | null>(null);
  useEffect(() => {
    if (!stretchWhenOpen) return;
    const there = currentPath === stretchWhenOpen;
    const gone = !resumePhoto && !there;
    if (there || gone) {
      setStretchWhenOpen(null);
      pickMode("stretch");
    }
  }, [stretchWhenOpen, currentPath, resumePhoto, pickMode]);
  // Auto-combine multiple stacks (Chris, 15 Dec: "skips the on to Stretch button and you just see the combine
  // progress like the combine progress had been ok'd"): once Stretch has the run's first stack open, the run's
  // stacks (only this run's, one grid already) are typed and merged as Combine would on OK. A run that already made
  // one SHO file (Dual-band SHO) has nothing left to combine; rows Combine can't take as they are (a type not
  // known, or a mix it doesn't merge) bring Combine up filled in instead, to say what's wrong.
  const [autoCombine, setAutoCombine] = useState<{ path: string; files: string[] } | null>(null);
  useEffect(() => {
    if (!autoCombine || mode !== "stretch" || stretchWhenOpen) return;
    const job = autoCombine;
    setAutoCombine(null);
    void (async () => {
      const pair = await astroStackPair(job.path).catch(() => null);
      if (pair?.sho) return;
      const rows: MergeRow[] = await Promise.all(job.files.map(async (path) => ({ path, kind: ((await astroStackKind(path).catch(() => null)) as MergeRow["kind"]) ?? null })));
      if (mergeProblem(rows)) setMergeAsk({ rows, single: job.path, align: false });
      else await mergeStacks(mergeResultOf(rows, false));
    })();
  }, [autoCombine, mode, stretchWhenOpen, mergeStacks]);
  useEffect(() => {
    if (!resumePhoto) return;
    if (photosByPath[resumePhoto]) {
      setCurrentPath(resumePhoto);
      setResumePhoto(null);
    } else if (progress && progress.total > 0 && progress.done >= progress.total) {
      setResumePhoto(null); // the photo is gone from the folder: stay on the first
    }
  }, [resumePhoto, photosByPath, progress]);
  // Which photo is open, remembered for the next start (Resume, and the home screen's picture).
  useEffect(() => {
    if (!currentPath) return;
    try {
      // Under the mode its folder was opened in: a folder still being read when the home screen's mode is
      // changed must not become the new mode's last photo.
      localStorage.setItem(LAST_PHOTO_KEY + (openFolderSuffix.current ?? memorySuffix.current), currentPath);
    } catch {
      // Not fatal.
    }
  }, [currentPath]);

  // The picked mask, with a mask tool open (its numbers are the bottom panel's then).
  const maskMode = gradientTool;
  const pickedMask = maskMode && maskPicked >= 0 ? (gradients[maskPicked] ?? null) : null;
  const maskTarget = useRef<{ index: number; gradient: Gradient } | null>(null);
  maskTarget.current = pickedMask ? { index: maskPicked, gradient: pickedMask } : null;
  const maskModeRef = useRef(maskMode);
  maskModeRef.current = maskMode;
  const setSlider = useCallback(
    (id: string, value: number) => {
      if (!currentPath) return;
      // The main panel's People Mask sliders: the photo's subject mask's own Exposure / Contrast (one
      // undo step per drag, shared with the Masks panel's for that mask).
      const subjectField = SUBJECT_SLIDERS[id];
      if (subjectField) {
        const list = editState.current.gradientsByPath[currentPath] ?? [];
        const index = mainSubjectIndex(list);
        if (index < 0) return;
        record(currentPath, `gradient:${index}:${subjectField}`);
        setGradientsByPath((prev) => {
          const now = [...(prev[currentPath] ?? [])];
          if (!now[index]) return prev;
          now[index] = { ...now[index], [subjectField]: value };
          return { ...prev, [currentPath]: now };
        });
        return;
      }
      // A mask tool open: the picked mask's slider, never the photo's (the others do nothing).
      if (maskModeRef.current) {
        const t = maskTarget.current;
        if (!t || !isMaskSlider(id)) return;
        // Moving a slider hides the red mask, so the effect itself can be seen (Show mask brings it back).
        setMaskShow(false);
        record(currentPath, `gradient:${t.index}:${id}`);
        const g = { ...t.gradient, [id]: value };
        maskTarget.current = { index: t.index, gradient: g };
        setGradientsByPath((prev) => {
          const list = [...(prev[currentPath] ?? [])];
          if (!list[t.index]) return prev;
          list[t.index] = { ...list[t.index], [id]: value };
          return { ...prev, [currentPath]: list };
        });
        return;
      }
      record(currentPath, `slider:${id}`);
      setEdits((prev) => ({ ...prev, [currentPath]: { ...prev[currentPath], [id]: value } }));
    },
    [currentPath, record],
  );
  /** The BW button: black and white on or off. Off leaves nothing in the edit, so the colour comes back as it was. */
  const toggleBw = useCallback(() => {
    if (!currentPath || maskModeRef.current) return;
    record(currentPath, null);
    setEdits((prev) => {
      const { bw, ...rest } = (prev[currentPath] ?? {}) as Record<string, number>;
      return withEntry(prev, currentPath, bw ? (Object.keys(rest).length ? (rest as Adjustments) : undefined) : ({ ...rest, bw: 1 } as Adjustments));
    });
  }, [currentPath, record]);
  // What the bottom panel (and the slider keys) show and move: the photo's values, or with a
  // mask tool open the picked mask's for the sliders masks have.
  const subjectIndex = mainSubjectIndex(gradients);
  const subjectMask = subjectIndex >= 0 ? gradients[subjectIndex] : null;
  const panelValues: Adjustments = useMemo(() => {
    const own = { ...values, subjectExposure: subjectMask?.exposure ?? 0, subjectContrast: subjectMask?.contrast ?? 0 };
    if (!maskMode) return own;
    const out = { ...own } as Record<string, number>;
    for (const id of MASK_SLIDER_IDS) out[id] = pickedMask ? (pickedMask[id] as number) : 0;
    return out as Adjustments;
  }, [maskMode, values, pickedMask, subjectMask]);
  const panelNeutrals: Adjustments = useMemo(() => {
    if (!maskMode) return neutrals;
    const out = { ...neutrals } as Record<string, number>;
    for (const id of MASK_SLIDER_IDS) out[id] = 0;
    return out as Adjustments;
  }, [maskMode, neutrals]);
  // A slider's definition as the keys use it: the mask's version with a mask tool open.
  const defOf = useCallback(
    (id: string): SliderDef | undefined => {
      const def = SLIDERS_BY_ID[id];
      if (!def || !maskModeRef.current) return def;
      return maskSliderDef(def) ?? undefined;
    },
    [],
  );

  // Auto level / auto keystone, for one photo (the Keystone panel's buttons)
  // or many (Straighten in the top bar). The paths are fixed when the button
  // is pressed, even if the user moves on. One undo step per photo changed.
  // The photo remembers which was applied (`autoTransform`: 1 level, 2 level +
  // keystone), so the panel's button shows as on and a second click turns it off.
  const [autoBusy, setAutoBusy] = useState<"level" | "keystone" | null>(null);
  const straighten = useCallback(
    async (kind: "level" | "keystone", paths: string[]) => {
      if (paths.length === 0) return;
      setAutoBusy(kind);
      const batch = paths.length > 1;
      let noLines = 0;
      let levelOnly = 0;
      let failed = 0;
      let done = 0;
      // Many photos: as a look applied to all (applyAutoStyle). The photo on screen first, then outward
      // from it; several measured at once (at background priority); their changes put into the edits
      // a few times a second; each photo's full picture (loupe and thumbnail) rendered in the
      // background as it's done, no bar, its icons appearing on its thumbnail when it's rendered.
      const here = Math.max(0, photos.findIndex((p) => p.path === currentPath));
      const order = new Map(photos.map((p, i) => [p.path, i]));
      const ordered = batch ? [...paths].sort((a, b) => Math.abs((order.get(a) ?? 0) - here) - Math.abs((order.get(b) ?? 0) - here)) : paths;
      let pending: Record<string, Partial<Adjustments>> = {};
      let queued: string[] = [];
      const flush = () => {
        const changes = pending;
        const render = queued;
        pending = {};
        queued = [];
        if (Object.keys(changes).length) {
          setEdits((prev) => {
            const out = { ...prev };
            for (const [p, c] of Object.entries(changes)) out[p] = { ...prev[p], ...c };
            return out;
          });
        }
        if (render.length) prepareFull(render);
      };
      const timer = batch ? window.setInterval(flush, 250) : null;
      const one = async (path: string) => {
        try {
          const result = await autoTransform(path);
          // Level: only lines that agree, within 10 degrees (transform.rs level_of); else left alone.
          if ((kind === "keystone" ? result.lineCount : result.levelLineCount) === 0) {
            noLines++;
            return;
          }
          // From scratch: any earlier keystone (Vertical, Horizontal, its Scale) gone first, so Level
          // after Keystone is a plain turn.
          const changes: Adjustments = { rotate: roundRotate(kind === "keystone" ? result.rotateDeg : result.rotateLevelDeg), vertical: 0, horizontal: 0, scale: 100, autoTransform: 1 };
          if (kind === "keystone") {
            if (result.verticalTiltDeg === null) levelOnly++;
            else {
              changes.vertical = tiltToVertical(result.verticalTiltDeg);
              changes.autoTransform = 2;
            }
          }
          // Zoomed just enough to crop out the white the turn (and keystone) uncovers, as Lightroom's
          // Constrain Crop: one photo (the Keystone panel's buttons) or many.
          // (At most the slider's 150%: a steeper warp keeps a little white there.)
          changes.scale = Math.min(150, changes.autoTransform === 2 ? result.coverScaleKeystone : result.coverScaleLevel);
          record(path, null);
          markReady([path], false);
          // Readable straight away (as restore's), so its full render, made next, has the change.
          const st = editState.current;
          editState.current = { ...st, edits: { ...st.edits, [path]: { ...st.edits[path], ...changes } } };
          if (!batch || path === currentPath) setEdits((prev) => ({ ...prev, [path]: { ...prev[path], ...changes } }));
          else {
            pending[path] = changes;
            queued.push(path);
          }
        } catch (e) {
          failed++;
          if (!batch) setError(`Auto ${kind} failed: ${e}`);
        } finally {
          done++;
        }
      };
      try {
        // Their saved edits first (see loadEditsRef), so the turn goes on top of them (a look kept).
        await loadEditsRef.current(ordered);
        const next = { i: 0 };
        const workers = batch ? Math.min(8, Math.max(1, Math.floor(cores.current / 4)), ordered.length) : 1;
        await Promise.all(
          Array.from({ length: workers }, async () => {
            while (next.i < ordered.length) await one(ordered[next.i++]);
          }),
        );
      } finally {
        if (timer !== null) window.clearInterval(timer);
        flush();
        setAutoBusy(null);
      }
      if (!batch) {
        if (noLines) setError("No straight lines found to level on in this photo.");
        else if (levelOnly) setError("Not enough vertical lines for auto keystone, so the photo was only levelled.");
        return;
      }
      const changed = paths.length - noLines - failed;
      setNotice(
        `${kind === "keystone" ? "Levelled and keystoned" : "Levelled"} ${changed} photo${changed === 1 ? "" : "s"}` +
          (levelOnly ? `; ${levelOnly} only levelled (too few verticals)` : "") +
          (noLines ? `; ${noLines} left alone (no straight lines)` : "") +
          (failed ? `; ${failed} couldn't be read` : "") + ".",
      );
    },
    [record, photos, currentPath, markReady, prepareFull],
  );
  const autoActive: "level" | "keystone" | null = values.autoTransform === 2 ? "keystone" : values.autoTransform === 1 ? "level" : null;
  const runAutoTransform = useCallback(
    (kind: "level" | "keystone") => {
      const path = currentPath;
      if (!path) return;
      if (kind === autoActive) {
        // Off: straight back to no rotation or keystone, one undo step.
        record(path, null);
        setEdits((prev) => {
          const { autoTransform: _, ...rest } = prev[path] ?? {};
          return { ...prev, [path]: { ...rest, rotate: 0, vertical: 0, horizontal: 0, scale: 100 } };
        });
        return;
      }
      void straighten(kind, [path]);
    },
    [currentPath, straighten, autoActive, record],
  );

  const setCurves = useCallback(
    (next: Curves) => {
      if (!currentPath) return;
      record(currentPath, "curves");
      setCurvesByPath((prev) => ({ ...prev, [currentPath]: next }));
    },
    [currentPath, record],
  );

  const setGrade = useCallback(
    (next: Grade) => {
      if (!currentPath) return;
      record(currentPath, "grade");
      setGradeByPath((prev) => ({ ...prev, [currentPath]: next }));
    },
    [currentPath, record],
  );

  const setMixer = useCallback(
    (next: Mixer) => {
      if (!currentPath) return;
      record(currentPath, "mixer");
      setMixerByPath((prev) => ({ ...prev, [currentPath]: next }));
    },
    [currentPath, record],
  );

  /** A Creative panel change (Bokeh now); `key` merges a drag into one undo step. */
  const setBokeh = useCallback(
    (patch: Partial<Bokeh>, key: string | null = null) => {
      if (!currentPath) return;
      const path = currentPath;
      record(path, key);
      setCreativeByPath((prev) => withEntry(prev, path, withBokeh(prev[path], patch)));
    },
    [currentPath, record],
  );
  /** The selected Relight light: its sliders show and Place moves it. */
  const [selectedLight, setSelectedLight] = useState<number | null>(null);
  // Each photo starts with nothing selected in Relight: a light picked on the last photo must not
  // carry over (its number may name another light here, or none).
  useEffect(() => {
    setSelectedLight(null);
  }, [currentPath]);
  /** A Relight change (its ambient, relief), `key` merging a drag into one undo step. */
  const setRelight = useCallback(
    (patch: Partial<Creative["relight"]>, key: string | null = null) => {
      if (!currentPath) return;
      const path = currentPath;
      record(path, key);
      setCreativeByPath((prev) => withEntry(prev, path, withRelight(prev[path], patch)));
    },
    [currentPath, record],
  );
  /** One light changed. */
  const setLight = useCallback(
    (id: number, patch: Partial<Creative["relight"]["lights"][number]>, key: string | null = null) => {
      if (!currentPath) return;
      const path = currentPath;
      record(path, key);
      setCreativeByPath((prev) => withEntry(prev, path, withLight(prev[path], id, patch)));
    },
    [currentPath, record],
  );
  /** A light added of `kind`, which then becomes the selected one. */
  const addLightTo = useCallback(
    (kind: LightKind, typeId?: string, place?: Partial<Creative["relight"]["lights"][number]>) => {
      if (!currentPath) return;
      const path = currentPath;
      record(path, null);
      setCreativeByPath((prev) => {
        const next = addLight(prev[path], kind, typeId, place);
        setSelectedLight(next.relight.lights[next.relight.lights.length - 1]?.id ?? null);
        return withEntry(prev, path, next);
      });
    },
    [currentPath, record],
  );
  /** A light removed. */
  const removeLightFrom = useCallback(
    (id: number) => {
      if (!currentPath) return;
      const path = currentPath;
      record(path, null);
      setCreativeByPath((prev) => withEntry(prev, path, removeLight(prev[path], id)));
      setSelectedLight((cur) => (cur === id ? null : cur));
    },
    [currentPath, record],
  );

  /** A Mist change; `key` merges a drag into one undo step. */
  const setMist = useCallback(
    (patch: Partial<Mist>, key: string | null = null) => {
      if (!currentPath) return;
      const path = currentPath;
      record(path, key);
      setCreativeByPath((prev) => withEntry(prev, path, withMist(prev[path], patch)));
    },
    [currentPath, record],
  );
  /** The Depth Scope's focus plane dragged: the nearest real pixel at that depth becomes the focus. */
  const pickFocusAtDepth = useCallback(
    (control: number) => {
      if (!currentPath) return;
      beginTint();
      bokehFocusNearest(currentPath, control)
        .then((f) => setBokeh({ focusU: f.u, focusV: f.v, focusAuto: false }, "creative:focus"))
        .catch(() => undefined);
    },
    [currentPath, setBokeh, beginTint],
  );
  /** The Depth Scope's range planes dragged: the gap beyond the f-number's own zone sets Focus range. */
  const setCreativePlanes = useCallback(
    (p: ScopePlanes, key: string | null) => {
      beginTint();
      const centre = p.focus ?? (p.near + p.far) / 2;
      const nearGap = p.near - (creativeZone?.near ?? centre);
      const farGap = (creativeZone?.far ?? centre) - p.far;
      const range = (key === "scope:near" ? nearGap : key === "scope:far" ? farGap : Math.max(nearGap, farGap)) * 2;
      setBokeh({ focusRange: Math.min(100, Math.max(0, range * 100)) }, key);
    },
    [setBokeh, beginTint, creativeZone],
  );

  const setCrop = useCallback(
    (next: Crop) => {
      if (!currentPath) return;
      record(currentPath, "crop");
      setCropByPath((prev) => ({ ...prev, [currentPath]: next }));
    },
    [currentPath, record],
  );
  // Changing photo closes the crop tool.
  useEffect(() => setCropping(false), [currentPath]);

  const setProfile = useCallback(
    (next: ProfileId | "asIs") => {
      if (!currentPath) return;
      record(currentPath, "profile");
      // A finished picture (astro): the profile goes on top of it, and "As is" takes it off.
      if (isFinishedPicture(currentPath)) {
        setEdits((prev) => {
          const { [PROFILE_ON_FINISHED]: _was, ...rest } = (prev[currentPath] ?? {}) as Record<string, number>;
          const edit = next === "asIs" ? rest : { ...rest, [PROFILE_ON_FINISHED]: 1 };
          return withEntry(prev, currentPath, Object.keys(edit).length ? (edit as (typeof prev)[string]) : undefined);
        });
      }
      setProfileByPath((prev) => withEntry(prev, currentPath, next === "asIs" ? undefined : next));
    },
    [currentPath, record],
  );

  // Lens corrections (the Lens button). "Correct lenses automatically" is app-wide (each
  // photo by its own lens, so mixed shoots just work); a photo can be switched on or off by
  // itself. Nothing is redone in the background: each photo is corrected when it's next shown
  // or exported (the change is small, not worth re-rendering a whole folder for).
  const [lensAuto, setLensAutoState] = useState(() => {
    try {
      return localStorage.getItem(LENS_AUTO_KEY) === "1";
    } catch {
      return false;
    }
  });
  // Bumped when a lens is chosen or profiles are added: renders aren't taken from the cache.
  const [lensRev, setLensRev] = useState(0);
  // Astro mode: no automatic lens corrections (frames are prepared before stacking, Chris 26 Nov);
  // the setting itself is kept for photography.
  lensPrefs.auto = lensAuto && !hidden("lens");
  lensPrefs.rev = lensRev;
  const setLensAuto = useCallback(
    (on: boolean) => {
      try {
        localStorage.setItem(LENS_AUTO_KEY, on ? "1" : "0");
      } catch {
        // Not kept past this session.
      }
      lensPrefs.auto = on;
      setLensAutoState(on);
    },
    [],
  );
  const setLensPhoto = useCallback(
    (on: boolean) => {
      if (!currentPath) return;
      record(currentPath, "lens");
      setEdits((prev) => ({ ...prev, [currentPath]: { ...prev[currentPath], lensCorrect: on ? 100 : 0 } }));
    },
    [currentPath, record],
  );
  // Several of the photo's settings at once, as one undo step per `key` (Defringe's hue range).
  const setPhotoValues = useCallback(
    (changes: Record<string, number>) => {
      if (!currentPath) return;
      record(currentPath, `values:${Object.keys(changes).sort().join(",")}`);
      setEdits((prev) => ({ ...prev, [currentPath]: { ...prev[currentPath], ...changes } }));
    },
    [currentPath, record],
  );
  // The pickers (Lightroom's eyedroppers): White balance (W/B panel) and Defringe (Lens menu).
  // Waiting for one click on the photo, then closed; another photo, or Esc, closes it too.
  const [picker, setPicker] = useState<PickerKind | null>(null);
  // The pickers' messages float over the photo for a few seconds: the notice banner sits in the
  // page's flow, so it pushed the photo down (the jump after a pick, 1 Nov).
  const [pickNote, setPickNote] = useState<string | null>(null);
  useEffect(() => {
    if (!pickNote) return;
    const t = window.setTimeout(() => setPickNote(null), 3500);
    return () => window.clearTimeout(t);
  }, [pickNote]);
  useEffect(() => setPicker(null), [currentPath]);
  const togglePicker = useCallback((kind: PickerKind) => setPicker((p) => (p === kind ? null : kind)), []);
  // A picker needs the photo's own click layer: the Bokeh brush makes way for it.
  useEffect(() => {
    if (picker) setBokehBrush(false);
  }, [picker]);
  const pickAt = useCallback(
    async (kind: PickerKind, x: number, y: number) => {
      const path = currentPath;
      if (!path) return;
      setPicker(null);
      try {
        if (kind === "light") {
          const f = await bokehFocus(path, engineSettingsRef.current, x, y);
          record(path, null);
          const current = normalizeCreative(creativeByPath[path]);
          const light = current.relight.lights.find((l) => l.id === selectedLight);
          if (!light) {
            setPickNote("Add a light first, then Place it");
            return;
          }
          setCreativeByPath((prev) => withEntry(prev, path, withLight(prev[path], light.id, { u: f.u, v: f.v })));
          setPickNote(`Light ${light.id} placed${f.sky > 0.5 || !Number.isFinite(f.metres) ? "" : ` at ${f.metres < 10 ? f.metres.toFixed(1) : Math.round(f.metres)} m`}`);
          return;
        }
        if (kind === "mistStart" || kind === "sun") {
          const f = await bokehFocus(path, engineSettingsRef.current, x, y);
          record(path, null);
          if (kind === "mistStart") {
            setMist({ start: Math.max(normalizeCreative(creativeByPath[path]).mist.far, Math.round(f.control * 100)) }, null);
            setPickNote(`Fog comes as near as ${f.sky > 0.5 || !Number.isFinite(f.metres) ? "the sky" : `${f.metres < 10 ? f.metres.toFixed(1) : Math.round(f.metres)} m`}`);
          } else {
            setMist({ glowU: f.u, glowV: f.v, glow: Math.max(25, creativeByPath[path]?.mist?.glow ?? 0) }, null);
            setPickNote("Sun placed for the fog's glow");
          }
          return;
        }
        if (kind === "focus") {
          const f = await bokehFocus(path, engineSettingsRef.current, x, y);
          record(path, null);
          setCreativeByPath((prev) => ({ ...prev, [path]: withBokeh(prev[path], { focusU: f.u, focusV: f.v, focusAuto: false }) }));
          setPickNote(f.sky > 0.5 || !Number.isFinite(f.metres) ? "Focus picked (sky: it has no distance)" : `Focus picked: ${f.metres < 10 ? f.metres.toFixed(1) : Math.round(f.metres)} m`);
          return;
        }
        const p = await pickColour(path, engineSettingsRef.current, x, y);
        if (kind === "wb") {
          if (p.temperature == null || p.tint == null) {
            setPickNote("No white balance from there: pick something lighter and closer to grey");
            return;
          }
          record(path, null);
          setEdits((prev) => ({ ...prev, [path]: { ...prev[path], temperature: Math.round(p.temperature!), tint: Math.round(p.tint!) } }));
          return;
        }
        if (!p.fringe) {
          setPickNote("No fringe colour there: click right on the purple or green edge (zoom in to see it)");
          return;
        }
        const [kind2, lo, hi] = p.fringe;
        const cap = kind2 === "purple" ? "Purple" : "Green";
        const amount = editState.current.edits[path]?.[`defringe${cap}`] ?? 0;
        record(path, null);
        setEdits((prev) => ({
          ...prev,
          [path]: { ...prev[path], [`defringe${cap}HueLo`]: lo, [`defringe${cap}HueHi`]: hi, ...(amount > 0 ? {} : { [`defringe${cap}`]: 5 }) },
        }));
        setPickNote(`${cap} fringe picked: hue ${lo}–${hi}${amount > 0 ? "" : ", amount 5"}`);
      } catch (e) {
        setPickNote(`Couldn't read the colour there: ${e}`);
      }
    },
    [currentPath, record, setMist, creativeByPath, selectedLight],
  );
  // A lens chosen for every photo with this EXIF lens name: remembered by the engine; the
  // photos with that name (read from their metadata) are redone.
  const chooseLens = useCallback(
    async (exif: string, lensId: number) => {
      try {
        await lensChoose(exif, lensId);
        lensPrefs.rev += 1;
        setLensRev(lensPrefs.rev);
      } catch (e) {
        setError(`Couldn't choose the lens: ${e}`);
      }
    },
    [],
  );
  const loadLensProfiles = useCallback(async () => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const chosen = await open({ multiple: true, title: "Load lens profiles (Lensfun .xml)", filters: [{ name: "Lensfun lens profiles", extensions: ["xml", "XML"] }] });
    const paths = chosen ? (Array.isArray(chosen) ? chosen : [chosen]) : [];
    if (!paths.length) return;
    try {
      const [added, problems] = await lensAddProfiles(paths);
      if (added.length) {
        lensPrefs.rev += 1;
        setLensRev(lensPrefs.rev);
      }
      const parts = [];
      if (added.length) parts.push(`Lens profiles added: ${added.join(", ")}.`);
      if (problems.length) parts.push(`Not added: ${problems.join("; ")}.`);
      setNotice(parts.join(" ") || null);
    } catch (e) {
      setError(`Couldn't load the lens profiles: ${e}`);
    }
  }, []);

  // Lightroom settings (a preset, or a photo's own Lightroom edit) applied to
  // some photos: each keeps its own state for whatever the settings leave out.
  const applyLightroomTo = useCallback(
    (paths: string[], lr: LightroomSettings) => {
      // On each photo's edit as it is now (editState: the latest, saved edits just loaded included),
      // merged: what the look doesn't set (a Level's rotation, a crop) stays as it was.
      const now = editState.current;
      const next = paths.map((p) => ({
        path: p,
        state: applyLightroom(
          {
            edits: now.edits[p] ?? {},
            profile: now.profileByPath[p] ?? startProfileRef.current,
            mixer: now.mixerByPath[p] ?? DEFAULT_MIXER,
            curves: now.curvesByPath[p] ?? DEFAULT_CURVES,
            grade: now.gradeByPath[p] ?? DEFAULT_GRADE,
          },
          lr,
          adobeAvailable,
        ),
      }));
      const pick = <T,>(key: (s: (typeof next)[number]["state"]) => T) =>
        Object.fromEntries(next.map(({ path, state }) => [path, key(state)]));
      const edits = pick((s) => s.edits);
      const profiles = pick((s) => s.profile);
      // A preset leaves the profile picked for a TIFF itself (astro) as it is.
      for (const p of paths) if (now.edits[p]?.[PROFILE_ON_FINISHED] && now.profileByPath[p]) profiles[p] = now.profileByPath[p];
      const mixers = pick((s) => s.mixer);
      const curves = pick((s) => s.curves);
      const grades = pick((s) => s.grade);
      setEdits((prev) => ({ ...prev, ...edits }));
      setProfileByPath((prev) => ({ ...prev, ...profiles }));
      setMixerByPath((prev) => ({ ...prev, ...mixers }));
      setCurvesByPath((prev) => ({ ...prev, ...curves }));
      setGradeByPath((prev) => ({ ...prev, ...grades }));
      // Readable straight away (as restore's), for what follows (a style's own white balance, renders).
      editState.current = {
        ...now,
        edits: { ...now.edits, ...edits },
        profileByPath: { ...now.profileByPath, ...profiles },
        mixerByPath: { ...now.mixerByPath, ...mixers },
        curvesByPath: { ...now.curvesByPath, ...curves },
        gradeByPath: { ...now.gradeByPath, ...grades },
      };
    },
    [adobeAvailable],
  );

  // Presets (RapidOne's own, in the app's presets folder; Lightroom presets
  // are converted into them on import). Sorted by name in the menu.
  const [presets, setPresets] = useState<RapidPreset[]>([]);
  const reloadPresets = useCallback(() => {
    listPresets()
      .then((texts) => setPresets(texts.map(parsePreset).filter((p): p is RapidPreset => p !== null)))
      .catch((e) => setError(`Couldn't read the presets: ${e}`));
  }, []);
  useEffect(reloadPresets, [reloadPresets]);

  // Auto Style: white balance and exposure learned from the photographer's
  // own edits, for this photo or every photo in the folder (one undo step each).
  const [autoStyles, setAutoStyles] = useState<AutoStyle[]>([]);
  const [autoStyleProgress, setAutoStyleProgress] = useState<string | null>(null);
  // How far the running job is (0-1), for the fill inside the Style button; null while a stage has
  // no count (it then shows a dimmer full fill).
  const [autoStyleFraction, setAutoStyleFraction] = useState<number | null>(null);
  const reloadStyles = useCallback(() => {
    autoStyleList().then(setAutoStyles).catch(() => setAutoStyles([]));
  }, []);
  useEffect(reloadStyles, [reloadStyles]);

  // Train Style / Increase training: progress on the Style button while it
  // runs (reading the edits, then training), a notice when done.
  const trainStyle = useCallback(
    async (name: string, folders: string[], style?: AutoStyle) => {
      setAutoStyleProgress("Training…");
      setAutoStyleFraction(null);
      const unlisten = await onStyleProgress((p) => {
        const share = p.done / Math.max(p.total, 1);
        const pct = Math.round(share * 100);
        setAutoStyleProgress(
          p.stage === "reading" ? `Reading edits ${p.done}/${p.total}` : p.stage === "checking" ? "Checking contrast…" : `Training ${pct}%`,
        );
        // One fill for the whole job: reading the edits is most of the time (a RAW decode each),
        // so it fills the first 70%, training the rest.
        setAutoStyleFraction(p.stage === "reading" ? 0.7 * share : p.stage === "checking" ? 0.7 : 0.7 + 0.3 * share);
      });
      try {
        const trained = await autoStyleTrain(name, folders, style?.path);
        const added = style ? trained.photos - style.photos : trained.photos;
        setNotice(
          style
            ? `"${trained.name}" now knows ${trained.photos.toLocaleString()} photos from ${trained.shoots} shoots (${added.toLocaleString()} added).`
            : `Style "${trained.name}" trained on ${trained.photos.toLocaleString()} edited photos from ${trained.shoots} shoot${trained.shoots === 1 ? "" : "s"}. It's in the Style menu.`,
        );
        reloadStyles();
      } catch (e) {
        setError(`${style ? "Increase training" : "Train Style"} failed: ${e}`);
      } finally {
        unlisten();
        setAutoStyleProgress(null);
        setAutoStyleFraction(null);
      }
    },
    [reloadStyles],
  );
  // Export / Import style: a style file copied out to a folder, or style files brought in (a name
  // already taken comes in as "(imported)", so nothing is replaced).
  const exportStyle = useCallback(async (style: AutoStyle, folderChosen: string) => {
    try {
      await autoStyleExport(style.path, folderChosen);
      setNotice(`Style "${style.name}" exported to ${folderChosen}. Bring it in on another computer with Import style preset.`);
    } catch (e) {
      setError(`Couldn't export the style: ${e}`);
    }
  }, []);
  const exportAllStyles = useCallback(
    async (folderChosen: string) => {
      let n = 0;
      const failed: string[] = [];
      for (const style of autoStyles) {
        try {
          await autoStyleExport(style.path, folderChosen);
          n += 1;
        } catch {
          failed.push(style.name);
        }
      }
      if (n > 0) setNotice(`${n} style${n === 1 ? "" : "s"} exported to ${folderChosen}. Bring them in on another computer with Import style preset.`);
      if (failed.length > 0) setError(`Couldn't export: ${failed.join(", ")}.`);
    },
    [autoStyles],
  );
  const importStyles = useCallback(
    async (files: string[]) => {
      try {
        const [added, failed] = await autoStyleImport(files);
        if (added.length > 0) setNotice(`Imported ${added.length} style${added.length === 1 ? "" : "s"}: ${added.map((s) => s.name).join(", ")}.`);
        if (failed.length > 0) setError(`Not a RapidOne style: ${failed.join(", ")}.`);
        reloadStyles();
      } catch (e) {
        setError(`Couldn't import the styles: ${e}`);
      }
    },
    [reloadStyles],
  );
  // Denoise all: the Noise slider on every photo shot at `minIso` or above (one undo step each);
  // photos below it, or with no ISO in their file, keep theirs.
  const [denoiseProgress, setDenoiseProgress] = useState<string | null>(null);
  // People mask: all photos. Each photo without a plain subject mask gets one (one undo step each,
  // nothing else of its edit changed), then every photo's subject is found in turn in the background
  // (an AI model, 3-4 s each; kept in the folder's cache, so photos done before are quick), the photo
  // on screen first; then their pictures are brought up to date as a style's are.
  const [subjectProgress, setSubjectProgress] = useState<string | null>(null);
  const [subjectFraction, setSubjectFraction] = useState<number | null>(null);
  // Its × (Chris, 27 Nov: clicked by accident, no way out): the run stops after the photo being
  // looked at now (one model call, a few seconds, can't be cut short; its result is just cached),
  // and every photo loses the mask it added and that undo step, as if it had never run.
  const subjectCancelRef = useRef(false);
  const cancelSubjectAll = useCallback(() => {
    if (!subjectCancelRef.current) {
      subjectCancelRef.current = true;
      setSubjectProgress("Stopping…");
      setSubjectFraction(null);
    }
  }, []);
  // `lead`: The Works' style summary, put before this run's own (its style stays on a cancel).
  const applySubjectAll = useCallback(async (lead?: string) => {
    subjectCancelRef.current = false;
    const here = Math.max(0, photos.findIndex((p) => p.path === currentPath));
    const all = photos.map((p, i) => ({ p: p.path, d: Math.abs(i - here) })).sort((a, b) => a.d - b.d).map((x) => x.p);
    if (all.length === 0) return;
    // Their saved edits first (see loadEditsRef), so the mask goes on top of their own masks.
    await loadEditsRef.current(all);
    const st = editState.current;
    const adding = all.filter((p) => mainSubjectIndex(st.gradientsByPath[p] ?? []) < 0);
    // What was added to each photo, and its undo step, so a cancel can take back just those.
    const addedMask = new Map<string, Gradient>();
    const addedStep = new Map<string, Snapshot | undefined>();
    // Their sparkle (picture up to date) as it was, to give back to those a cancel puts back.
    const wasReady = ready;
    if (adding.length) {
      for (const p of [...adding].reverse()) {
        record(p, null);
        const past = histories.current[p]?.past ?? [];
        addedStep.set(p, past[past.length - 1]);
      }
      for (const p of adding) addedMask.set(p, newGradient("subject", { x: 0.5, y: 0.5 }, { x: 0.5, y: 0.5 }));
      const added: Record<string, Gradient[]> = Object.fromEntries(
        adding.map((p) => [p, [...(st.gradientsByPath[p] ?? []), addedMask.get(p)!]]),
      );
      setGradientsByPath((prev) => ({ ...prev, ...added }));
      editState.current = { ...st, gradientsByPath: { ...st.gradientsByPath, ...added } };
      markReady(adding, false);
    }
    let done = 0;
    let missed = 0;
    setSubjectProgress(`Finding people 0/${all.length}`);
    setSubjectFraction(0);
    for (const p of all) {
      // A slider moved meanwhile goes first.
      while (interactingRef.current && !subjectCancelRef.current) await new Promise((r) => setTimeout(r, 150));
      if (subjectCancelRef.current) break;
      if (!(await findSubject(p).catch(() => false))) missed++;
      // Its picture brought up to date as soon as its subject is known (the photo on screen renders itself).
      if (p !== currentPath && adding.includes(p)) prepareFull([p]);
      done++;
      if (subjectCancelRef.current) break;
      setSubjectProgress(`Finding people ${done}/${all.length}`);
      setSubjectFraction(done / all.length);
    }
    if (subjectCancelRef.current) {
      subjectCancelRef.current = false;
      // Every photo it added a mask to goes back as it was (Chris, 27 Nov: "undo everything"),
      // reached or not: the added mask comes off (only that one, in case anything else was
      // changed meanwhile), and its undo step goes if nothing was done to the photo since.
      const reached = new Set(all.slice(0, done));
      const back = adding;
      if (back.length) {
        const now = editState.current.gradientsByPath;
        const restored: Record<string, Gradient[] | undefined> = {};
        for (const p of back) {
          const mask = addedMask.get(p);
          const list = (now[p] ?? []).filter((g) => g !== mask);
          restored[p] = list.length ? list : st.gradientsByPath[p];
          const h = histories.current[p];
          if (h && h.past.length && h.past[h.past.length - 1] === addedStep.get(p)) {
            h.past.pop();
            h.lastKey = null;
          }
        }
        setGradientsByPath((prev) => {
          let out = prev;
          for (const p of back) out = withEntry(out, p, restored[p]);
          return out;
        });
        let cur = editState.current.gradientsByPath;
        for (const p of back) cur = withEntry(cur, p, restored[p]);
        editState.current = { ...editState.current, gradientsByPath: cur };
        // Not reached: their picture was never redone, so their sparkle is as it was. Reached: their
        // picture was redone with the mask, so it's redone again without (the one on screen redoes itself).
        markReady(back.filter((p) => !reached.has(p) && wasReady.has(p)), true);
        const again = back.filter((p) => reached.has(p) && p !== currentPath);
        if (again.length) prepareFull(again);
      }
      setSubjectProgress(null);
      setSubjectFraction(null);
      setNotice(
        lead
          ? "Stopped finding people. The People masks it added are gone again; the style and straightening stay (Undo takes those back)."
          : "Stopped finding people. The photos are back as they were before.",
      );
      return;
    }
    setSubjectProgress(null);
    setSubjectFraction(null);
    setNotice(
      (lead ? `${lead} ` : "") +
      `People mask on ${all.length} photo${all.length === 1 ? "" : "s"}` +
        (adding.length < all.length ? ` (${all.length - adding.length} had one already)` : "") +
        (missed ? `; nobody found in ${missed}` : "") +
        ". People Mask Exposure and Contrast are in the main panel (Shift+P).",
    );
  }, [photos, currentPath, record, markReady, prepareFull, ready]);
  // The latest applySubjectAll, for The Works to call once its style pass is done (its own
  // closure's photos/ready are from before the pass).
  const applySubjectAllRef = useRef(applySubjectAll);
  applySubjectAllRef.current = applySubjectAll;
  const applyDenoiseAll = useCallback(
    async (minIso: number, amount: number) => {
      // The photo on screen first, then outward from it, so what you're looking at changes first.
      const here = Math.max(0, photos.findIndex((p) => p.path === currentPath));
      const all = photos.map((p, i) => ({ p: p.path, d: Math.abs(i - here) })).sort((a, b) => a.d - b.d).map((x) => x.p);
      if (all.length === 0) return;
      let read = 0;
      let unknown = 0;
      const isos = new Map<string, number>();
      const next = { i: 0 };
      setDenoiseProgress(`Reading ISO 0/${all.length}`);
      await Promise.all(
        Array.from({ length: Math.min(8, all.length) }, async () => {
          while (next.i < all.length) {
            const p = all[next.i++];
            const iso = await shotDetails(p).then((d) => d.iso).catch(() => null);
            if (iso == null) unknown++;
            else isos.set(p, iso);
            if (++read % 10 === 0) setDenoiseProgress(`Reading ISO ${read}/${all.length}`);
          }
        }),
      );
      const paths = all.filter((p) => (isos.get(p) ?? 0) >= minIso);
      if (paths.length) {
        // Their saved edits first (see loadEditsRef), so Noise goes on top of them.
        await loadEditsRef.current(paths);
        // The photo on screen recorded last, so it stays the one reopened next time.
        for (const p of [...paths].reverse()) record(p, null);
        markReady(paths, false);
        setEdits((prev) => {
          const out = { ...prev };
          for (const p of paths) out[p] = { ...prev[p], noise: amount };
          return out;
        });
        const st = editState.current;
        editState.current = { ...st, edits: { ...st.edits, ...Object.fromEntries(paths.map((p) => [p, { ...st.edits[p], noise: amount }])) } };
        prepareFull(paths.filter((p) => p !== currentPath));
      }
      setDenoiseProgress(null);
      setNotice(
        `Denoise ${amount} applied to ${paths.length} photo${paths.length === 1 ? "" : "s"} at ISO ${minIso.toLocaleString()} or above` +
          (unknown ? ` (${unknown} had no ISO in the file and were left as they were)` : "") +
          ".",
      );
    },
    [photos, currentPath, record, markReady, prepareFull],
  );
  const applyAutoStyle = useCallback(
    async (style: AutoStyle, scope: AutoStyleScope) => {
      // With "+ straighten": each photo levelled too, in the same pass (one render for both).
      const level = scope === "all-straighten" || scope === "works";
      // The Works: then a People mask on each photo's subject (Chris, 20 Dec).
      const works = scope === "works";
      const all = scope !== "photo";
      let levelled = 0;
      // The photo on screen first, then outward from it, so what you're looking at changes first.
      const here = Math.max(0, photos.findIndex((p) => p.path === currentPath));
      const paths =
        all
          ? photos.map((p, i) => ({ p: p.path, d: Math.abs(i - here) })).sort((a, b) => a.d - b.d).map((x) => x.p)
          : currentPath
            ? [currentPath]
            : [];
      if (paths.length === 0) return;
      // One undo step per photo for the whole style: its look first (every
      // setting the edits share; masks never), then each photo's white
      // balance, tint and exposure.
      // Their saved edits first (see loadEditsRef), so the look goes on top of them.
      await loadEditsRef.current(paths);
      for (const p of paths) record(p, null);
      markReady(paths, false);
      setLook(paths, { from: "style", name: style.name });
      const found = await autoStyleLook(style.path).catch(() => null);
      // A look from RapidOne edits: into preset settings as a preset saved from an edit is, so it goes
      // on exactly as one from an .xmp.
      const own = found?.rapidone ? snapshotFromEdit(found.rapidone) : null;
      const learned =
        found?.lightroom ??
        (own
          ? presetFromState(style.name, {
              edits: own.edits ?? {},
              profile: own.profile ?? startProfileRef.current,
              mixer: own.mixer ?? DEFAULT_MIXER,
              curves: own.curves ?? DEFAULT_CURVES,
              grade: own.grade ?? DEFAULT_GRADE,
            }).settings
          : null);
      // Never its noise reduction (Lightroom's Luminance becomes Noise): RapidOne's denoise is its
      // own, chosen per photo, not part of a look (Chris, 23 Oct).
      const look = learned && { ...learned, sliders: Object.fromEntries(Object.entries(learned.sliders).filter(([k]) => k !== "noise")) };
      if (look) applyLightroomTo(paths, look);
      let done = 0;
      let withContrast = false;
      const failed: string[] = [];
      // Several photos at once: each is a small RAW develop and a tiny network (about 0.13 s), so
      // one at a time left most of the cores idle.
      const next = { i: 0 };
      // Each photo's own settings gathered and put into the edits a few times a second, not one by one
      // (the whole interface redrew for each, about 60 a second, and editing stuttered meanwhile).
      let pending: Record<string, Partial<Adjustments>> = {};
      let queued: string[] = [];
      const flush = () => {
        const batch = pending;
        const render = queued;
        pending = {};
        queued = [];
        if (Object.keys(batch).length) {
          setEdits((prev) => {
            const out = { ...prev };
            for (const [p, own] of Object.entries(batch)) out[p] = { ...prev[p], ...own };
            return out;
          });
        }
        // Its full picture (loupe and thumbnail at once) follows in the background, nearest the photo
        // on screen first, no bar (Chris, 23 Oct: no thumbnail pass, no progress bar).
        if (render.length) prepareFull(render);
        setAutoStyleProgress(`Applying style ${done}/${paths.length}`);
        setAutoStyleFraction(done / Math.max(paths.length, 1));
      };
      const timer = window.setInterval(flush, 250);
      const one = async (p: string) => {
        try {
          // The style's own settings and (with "+ straighten") the level, worked out side by side.
          const [s, turn] = await Promise.all([autoStylePhoto(style.path, p), level ? autoTransform(p).catch(() => null) : null]);
          // Contrast too from a style that learned it (trained from 23 Oct); else its look's stands.
          const own: Partial<Adjustments> = {
            temperature: Math.round(s.temperature),
            tint: Math.round(s.tint),
            exposure: Math.round(s.exposure * 100) / 100,
            ...(s.contrast != null ? { contrast: Math.round(s.contrast) } : {}),
          };
          if (s.contrast != null) withContrast = true;
          // Levelled from scratch (any keystone gone), zoomed just enough to crop out the white the
          // turn uncovers (at most the slider's 150%), as Level all did.
          if (turn && turn.levelLineCount > 0) {
            Object.assign(own, { rotate: roundRotate(turn.rotateLevelDeg), vertical: 0, horizontal: 0, scale: Math.min(150, turn.coverScaleLevel), autoTransform: 1 });
            levelled++;
          }
          // The photo on screen at once (it's what you're looking at); the rest in the next batch.
          if (p === currentPath) setEdits((prev) => ({ ...prev, [p]: { ...prev[p], ...own } }));
          else pending[p] = own;
          // Readable straight away (as restore's), so its full render, made next, has the whole style.
          const st = editState.current;
          editState.current = { ...st, edits: { ...st.edits, [p]: { ...st.edits[p], ...own } } };
        } catch {
          failed.push(p);
        }
        // One whose own white balance couldn't be worked out still has the style's look.
        if (all && p !== currentPath) queued.push(p);
        done++;
      };
      setAutoStyleProgress(`Applying style 0/${paths.length}`);
      setAutoStyleFraction(0);
      await Promise.all(
        // A quarter of the cores' worth at once (8 on 32 cores, 4 on 16), so the rest stay free.
        Array.from({ length: Math.min(Math.min(8, Math.max(1, Math.floor(cores.current / 4))), paths.length) }, async () => {
          while (next.i < paths.length) await one(paths[next.i++]);
        }),
      );
      window.clearInterval(timer);
      flush();
      setAutoStyleProgress(null);
      setAutoStyleFraction(null);
      const summary =
        `Applied style "${style.name}"${look ? " (its look, then" : " ("} white balance, tint${withContrast ? ", exposure and contrast" : " and exposure"}) to ${done - failed.length} photo${done - failed.length === 1 ? "" : "s"}` +
          (level ? `, ${levelled} levelled` : "") +
          (failed.length
            ? `; ${failed.length} couldn't be read (${failed.slice(0, 3).map(baseName).join(", ")}${failed.length > 3 ? "…" : ""})${look ? `, so ${failed.length === 1 ? "it has" : "they have"} the look only` : ""}`
            : "") +
          ".";
      if (!works) {
        setNotice(summary);
        return;
      }
      // The Works: People mask on every photo, as its all-photos button does (its own progress, ×
      // and undo step per photo), once the style's edits have reached the interface (a frame, then
      // the next task), so it starts from them.
      await new Promise<void>((r) => requestAnimationFrame(() => setTimeout(r, 0)));
      await applySubjectAllRef.current(summary);
    },
    [photos, currentPath, record, applyLightroomTo, prepareFull, setLook],
  );

  const applyPreset = useCallback(
    (preset: RapidPreset, scope: PresetScope) => {
      // The photo on screen first, then outward from it, so what you're looking at changes first (as a style).
      const here = Math.max(0, photos.findIndex((p) => p.path === currentPath));
      const paths =
        scope === "all"
          ? photos.map((p, i) => ({ p: p.path, d: Math.abs(i - here) })).sort((a, b) => a.d - b.d).map((x) => x.p)
          : currentPath
            ? [currentPath]
            : [];
      if (paths.length === 0) return;
      // Their saved edits first (see loadEditsRef), so the preset goes on top of them.
      void loadEditsRef.current(paths).then(() => {
        // One undo step on each photo it touches.
        for (const p of paths) record(p, null);
        markReady(paths, false);
        applyLightroomTo(paths, preset.settings);
        setLook(paths, { from: "preset", name: preset.name });
        // Their full pictures (loupe and thumbnail at once) follow in the background, as a style's do.
        if (scope === "all") prepareFull(paths.filter((p) => p !== currentPath));
        // No "Preset applied" banner on every click (user, 28 Nov): only its warnings, if any.
        const warning = presetWarnings(preset.settings, adobeAvailable);
        if (warning) setNotice(warning);
      });
    },
    [photos, currentPath, applyLightroomTo, adobeAvailable, record, markReady, setLook, prepareFull],
  );

  const savePresetFromPhoto = useCallback(
    (name: string) => {
      if (!currentPath) return;
      const snap = snapshotOf(currentPath);
      const preset = presetFromPhoto(name, {
        edits: snap.edits ?? {},
        profile: snap.profile ?? startProfileRef.current,
        mixer: snap.mixer ?? DEFAULT_MIXER,
        curves: snap.curves ?? DEFAULT_CURVES,
        grade: snap.grade ?? DEFAULT_GRADE,
      }, defaultsFor(currentPath), asShotRef.current[currentPath]);
      savePreset(name, presetText(preset))
        .then(() => {
          reloadPresets();
          setNotice(`Preset "${name}" saved.`);
        })
        .catch((e) => setError(`Couldn't save the preset: ${e}`));
    },
    [currentPath, snapshotOf, reloadPresets],
  );

  const removePreset = useCallback(
    (name: string) => {
      deletePreset(name)
        .then(reloadPresets)
        .catch((e) => setError(`Couldn't delete the preset: ${e}`));
    },
    [reloadPresets],
  );

  // Import presets: a Lightroom .xmp is read, converted and saved as a
  // RapidOne preset (named as in Lightroom); a RapidOne backup (.rpp) is
  // saved as it is. The same name replaces a preset.
  const importLightroomPresets = useCallback(async () => {
    const chosen = await open({ multiple: true, filters: [{ name: "Presets (.xmp, RapidOne .rpp)", extensions: ["xmp", "XMP", "rpp", "RPP"] }] });
    const files = typeof chosen === "string" ? [chosen] : (chosen ?? []);
    if (files.length === 0) return;
    const names: string[] = [];
    const failed: string[] = [];
    for (const file of files) {
      const fileName = file.split(/[\\/]/).pop() ?? file;
      try {
        const preset = /\.rpp$/i.test(file) ? parsePreset(await readTextFile(file)) : presetFromLightroom(await readLightroomPreset(file), fileName);
        if (!preset) throw new Error("not a RapidOne preset");
        await savePreset(preset.name, presetText(preset));
        names.push(preset.name);
      } catch {
        failed.push(fileName);
      }
    }
    reloadPresets();
    if (names.length > 0) setNotice(`Imported ${names.length} preset${names.length === 1 ? "" : "s"}: ${names.join(", ")}.`);
    if (failed.length > 0) setError(`Couldn't read: ${failed.join(", ")}.`);
  }, [reloadPresets]);

  // Export every preset into a chosen folder, as a backup.
  const exportAllPresets = useCallback(async () => {
    const folderChosen = await open({ directory: true, multiple: false, title: "Folder for the presets backup" });
    if (typeof folderChosen !== "string") return;
    exportPresets(folderChosen)
      .then((n) => setNotice(`${n} preset${n === 1 ? "" : "s"} backed up to ${folderChosen}.`))
      .catch((e) => setError(`Couldn't export the presets: ${e}`));
  }, []);

  // The first time a photo is opened: its RapidOne sidecar (.rpd) if it has
  // one; if not, its Lightroom edit (XMP), which is then saved as the .rpd
  // straight away (by the writer below), so RapidOne takes over from there.
  const lightroomChecked = useRef(new Set<string>());
  const applyRef = useRef(applyLightroomTo);
  applyRef.current = applyLightroomTo;
  const editedRef = useRef(edits);
  editedRef.current = edits;
  // Per photo: the edit last written to its .rpd (JSON, to skip unchanged
  // writes), and where its edit first came from.
  const sidecarWritten = useRef(new Map<string, string>());
  const sidecarOrigin = useRef(new Map<string, SidecarFile["origin"]>());
  // Nudges the writer below when a photo needs an .rpd without its edit changing.
  const [sidecarTick, bumpSidecars] = useState(0);
  // Reads a photo's saved edit into the app once; asking again waits for (or
  // returns) the same load. Opening a photo does this, and so does Export for
  // photos not opened this session, so their .rpd edit is not missed. `quiet`:
  // no notice about a Lightroom edit being read.
  const editLoads = useRef(new Map<string, Promise<void>>());
  const ensureEditLoaded = useCallback(
    (path: string, quiet = false): Promise<void> => {
      const existing = editLoads.current.get(path);
      if (existing) return existing;
      lightroomChecked.current.add(path);
      const load = (async () => {
        const own = parseSidecar(await readSidecar(path).catch(() => null), path);
        // An empty edit of RapidOne's (written on first opening), or one taken from an earlier .xmp, gives
        // way to a Lightroom / Aftershoot .xmp written since: the backend says so by handing it over
        // (sidecar::lightroom_applies).
        const replaceable = own !== null && (!editHasContent(own.edit) || own.origin === "lightroom-xmp");
        const newerXmp = replaceable ? await readLightroomEdit(path).catch(() => null) : null;
        if (own && !newerXmp) {
          const snap = snapshotFromEdit(own.edit);
          sidecarOrigin.current.set(path, own.origin);
          const look = own.look ?? (own.origin === "lightroom-xmp" ? { from: "xmp" as const, name: "XMP edit" } : null);
          if (look) setLook([path], look);
          sidecarWritten.current.set(path, JSON.stringify([editFromSnapshot(snap), own.rating, own.pick, own.look ?? null]));
          restore(path, snap);
          // Astro's layered TIFF: the other layers' edits, which layer was picked, the hidden ones.
          // It always opens on its bottom layer (the Nebula; Chris, 6 Dec): if another was picked when
          // it was saved, that one's edit goes under its layer key and the bottom one's becomes the photo's.
          if (own.layers) {
            const l = own.layers;
            const bottom = l.order?.[0] ?? l.selected;
            for (const [name, e] of Object.entries(l.edits ?? {})) restore(tifLayerPath(path, name), snapshotFromEdit(e));
            if (bottom && l.selected && bottom !== l.selected) {
              restore(tifLayerPath(path, l.selected), snap);
              const b = snapshotFromEdit(l.edits?.[bottom] ?? { sliders: {} });
              restore(path, { ...b, crop: snap.crop });
              restore(tifLayerPath(path, bottom), {});
            }
            if (bottom) setTifLayerSel((prev) => ({ ...prev, [path]: bottom }));
            setTifLayerHidden((prev) => ({ ...prev, [path]: l.hidden ?? [] }));
          }
          return;
        }
        const lr = newerXmp ?? (await readLightroomEdit(path).catch(() => null));
        // Every photo opened gets an .rpd (an empty edit if it has none), so its
        // cached picture, which belongs to the .rpd, is kept for next time.
        sidecarWritten.current.set(path, "");
        bumpSidecars((n) => n + 1);
        if (!lr || Object.keys(editedRef.current[path] ?? {}).length > 0) return;
        sidecarOrigin.current.set(path, "lightroom-xmp");
        setLook([path], { from: "xmp", name: "XMP edit" });
        applyRef.current([path], lr);
        // Its crop too (converted from Lightroom's in preset.rs).
        const lrCrop = lr.crop;
        if (lrCrop) setCropByPath((prev) => withEntry(prev, path, lrCrop));
        const lrGradients = lr.gradients;
        if (lrGradients?.length) setGradientsByPath((prev) => withEntry(prev, path, lrGradients));
        if (!quiet) setNotice(describeApplied(lr, "XMP edit", adobeAvailable));
        // Let the state land, so the edit can be read back (Export does).
        await new Promise((resolve) => setTimeout(resolve, 100));
      })();
      editLoads.current.set(path, load);
      return load;
    },
    [adobeAvailable, restore],
  );
  // The open photo whose saved edit has loaded: it isn't rendered before then. Its picture from the
  // folder's cache shows meanwhile, and it's checked against the edit only once the edit is known
  // (before, an edit not yet read looked like none, and the photo was rendered unedited for nothing).
  useEffect(() => {
    if (!currentPath) return;
    const path = currentPath;
    // Only while this photo is still the open one: a slower load for a photo just left (a folder
    // opening on one photo, then settling on another) finished last and set its own name here, so the
    // open photo looked unloaded and never rendered, sliders and all (Windows, 24 Oct).
    let live = true;
    void ensureEditLoaded(path)
      .catch(() => undefined)
      .then(() => {
        if (live) setEditLoadedPath(path);
      });
    return () => {
      live = false;
    };
  }, [currentPath, ensureEditLoaded]);
  loadEditsRef.current = async (paths: string[]) => {
    await Promise.all(paths.map((p) => ensureEditLoaded(p, true)));
  };
  // Timelapse mode (Chris, 15 Dec plan): keyframes, the ramp and Deflicker over the folder's frames
  // (useTimelapse.ts). It does nothing in photography or astro.
  const loadTimelapseEdits = useCallback((paths: string[]) => loadEditsRef.current(paths), []);
  const timelapseEditsVersion = useMemo(
    () => ({}),
    [edits, curvesByPath, gradeByPath, mixerByPath, profileByPath, cropByPath, removalsByPath, gradientsByPath, creativeByPath],
  );
  // Only over a folder opened in timelapse: with photography's or astro's still open behind the home screen, it
  // measured their photos and wrote its timelapse.json into their folder (22 Dec).
  const tl = useTimelapse({
    active: timelapse && folderSuffix === TIMELAPSE_SUFFIX,
    folder,
    photosByPath,
    editsVersion: timelapseEditsVersion,
    snapshotOf,
    restore,
    loadEdits: loadTimelapseEdits,
    asShot,
  });
  // The home screen with a folder from another mode open (astro's, then Photography picked on the home
  // screen, or any other pair): it shows as if none were open, so it offers this mode's own resume or a
  // folder, and this mode's own last picture, never the other mode's (Chris, 16 and 22 Dec).
  const homeForeign = home && folder !== null && folderSuffix !== memorySuffix.current;
  // Timelapse's home picture next time: the open timelapse folder's first frame.
  const firstFrame = timelapse && folderSuffix === TIMELAPSE_SUFFIX ? (tl.frames[0]?.path ?? null) : null;
  useEffect(() => {
    if (!firstFrame) return;
    try {
      localStorage.setItem(TIMELAPSE_FIRST_FRAME_KEY, firstFrame);
    } catch {
      // No storage: the default picture next time.
    }
  }, [firstFrame]);
  onFrameEdited.current = (path: string) => {
    if (timelapse && path === currentPath) tl.markKeyframe(path);
  };
  // The ramp lines the timeline draws (the plan's default: Exposure, Kelvin, Tint).
  const timelineLines = useMemo<TimelineLine[]>(() => {
    if (!timelapse) return [];
    // A slider left at its neutral: 0, or for Kelvin and Tint the frame's as-shot value once known
    // (frames not read yet take their neighbour's, so the line doesn't drop to a made-up number).
    const of = (path: string, id: string): number | null => {
      const v = snapshotOf(path).edits?.[id];
      if (v !== undefined) return v;
      if (id === "temperature" || id === "tint") return asShot[path]?.[id] ?? null;
      return 0;
    };
    const filled = (vals: (number | null)[]): number[] => {
      const first = vals.find((v) => v !== null) ?? 0;
      let last = first;
      return vals.map((v) => (last = v ?? last));
    };
    return [
      { id: "exposure", label: "Exposure", colour: "#e8eef0" },
      { id: "temperature", label: "Kelvin", colour: "#e0b040" },
      { id: "tint", label: "Tint", colour: "#c45cd8" },
    ].map((l) => ({ ...l, values: filled(tl.frames.map((f) => of(f.path, l.id))) }));
    // snapshotOf reads the edits through a ref; timelapseEditsVersion changes with them.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [timelapse, tl.frames, timelapseEditsVersion, asShot]);
  const [renderAsk, setRenderAsk] = useState(false);
  const rampAdjust = useRef(tl.adjustRamp);
  rampAdjust.current = tl.adjustRamp;
  // Photos with an edit (the "edited" icon): from the edit itself once it's loaded (opened, or read
  // by a batch), else from what the folder read found in its .rpd / .xmp.
  const editedPaths = useMemo(() => {
    const out = new Set<string>();
    for (const photo of photos) {
      const has = editLoads.current.has(photo.path)
        ? Object.values(snapshotOf(photo.path)).some(
            (v) => v !== undefined && !(Array.isArray(v) && v.length === 0) && !(typeof v === "object" && !Array.isArray(v) && Object.keys(v).length === 0),
          )
        : Boolean(photo.edited);
      if (has) out.add(photo.path);
    }
    return out;
    // The edits' own maps: snapshotOf reads them through a ref.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [photos, edits, curvesByPath, gradeByPath, mixerByPath, profileByPath, cropByPath, removalsByPath, gradientsByPath, creativeByPath]);

  // Saves each photo's edit to its .rpd shortly after it changes (and once
  // straight after a Lightroom edit is read). Only photos with an edit, or
  // with an .rpd already, are written. At most 400 ms after a change even while
  // changes keep coming (a style going through a folder changes edits four times
  // a second, and a wait restarted by each held every .rpd back until the end).
  const sidecarSave = useRef<() => void>(() => {});
  const sidecarTimer = useRef<number | null>(null);
  useEffect(() => {
    sidecarSave.current = () => {
      const paths = new Set([
        ...Object.keys(edits),
        ...Object.keys(curvesByPath),
        ...Object.keys(gradeByPath),
        ...Object.keys(mixerByPath),
        ...Object.keys(profileByPath),
        ...Object.keys(cropByPath),
        ...Object.keys(removalsByPath),
        ...Object.keys(gradientsByPath),
        ...Object.keys(creativeByPath),
        ...sidecarWritten.current.keys(),
      ]);
      // RapidOne Streaming: while a device edits, this window saves nothing of its own (it follows
      // the device's saves below), so the two never write over each other.
      if (streamState.connected) return;
      for (const path of paths) {
        // A TIF layer's edit is saved in its file's .rpd (below), never one of its own.
        if (isTifLayerPath(path)) continue;
        const edit = editFromSnapshot(snapshotOf(path));
        // Astro's layered TIFF: the picked layer's edit is `edit`; the others', and the eyes, in `layers`.
        const tl = tifLayersByPath[path];
        const layers = tl
          ? {
              selected: tifLayerSel[path] ?? tl[0].name,
              order: tl.map((l) => l.name),
              hidden: tifLayerHidden[path] ?? [],
              edits: Object.fromEntries(
                [...tl.map((l) => l.name), TIF_BOTH]
                  .filter((name) => name !== (tifLayerSel[path] ?? tl[0].name))
                  .map((name) => [name, editFromSnapshot(snapshotOf(tifLayerPath(path, name)))]),
              ),
            }
          : undefined;
        const photo = photosByPath[path];
        // Only a style's or a preset's look is written (an XMP's is the origin).
        const found = looksRef.current[path];
        const look = found && found.from !== "xmp" ? found : undefined;
        const key = JSON.stringify([edit, photo?.rating, photo?.pick, look ?? null]) + (layers ? JSON.stringify(layers) : "");
        if (sidecarWritten.current.get(path) === key) continue;
        sidecarWritten.current.set(path, key);
        const text = sidecarText({
          origin: sidecarOrigin.current.get(path) ?? "rapidone",
          edit,
          ...(look ? { look } : {}),
          ...(photo ? { rating: photo.rating, pick: photo.pick } : {}),
          ...(layers ? { layers } : {}),
        });
        writeSidecar(path, text).catch((e) => setError(`Couldn't save the edit: ${e}`));
      }
    };
    if (sidecarTimer.current === null) {
      sidecarTimer.current = window.setTimeout(() => {
        sidecarTimer.current = null;
        sidecarSave.current();
      }, 400);
    }
  }, [edits, curvesByPath, gradeByPath, mixerByPath, profileByPath, cropByPath, removalsByPath, gradientsByPath, creativeByPath, photosByPath, snapshotOf, sidecarTick, looks, tifLayersByPath, tifLayerSel, tifLayerHidden]);

  // RapidOne Streaming, the computer's side (Chris, 27 Nov): while a device is connected this
  // window stays as it is behind its cover, doing no work of its own, and saves nothing (the
  // sidecar writer above). It only notes the photo the device has open; when streaming stops
  // the window reloads and opens that photo, reading every edit as the device saved it.
  useEffect(() => {
    if (isStreaming) return;
    let un: (() => void) | undefined;
    void listen<string>("stream-photo", (e) => {
      if (streamState.connected) streamState.devicePhoto = e.payload;
    }).then((u) => (un = u));
    return () => un?.();
  }, []);

  const toggleNames = useCallback(() => {
    setShowNames((prev) => {
      saveShowNames(!prev);
      return !prev;
    });
  }, []);

  const setKeyframe = tl.setKeyframe;
  const updateFlags = useCallback(
    (path: string, rating: number, pick: boolean) => {
      const previous = photosByPath[path];
      setPhotosByPath((prev) => (prev[path] ? { ...prev, [path]: { ...prev[path], rating, pick } } : prev));
      setRatingAndPick(path, rating, pick).catch((e) => {
        if (previous) setPhotosByPath((prev) => ({ ...prev, [path]: previous }));
        setError(`Couldn't save rating/pick: ${e}`);
      });
      // Timelapse (Chris, 16 Dec, as RapidRAW users know it): 5 stars makes the frame a keyframe, taking the
      // 5 stars off makes it an ordinary frame again. K still toggles a keyframe without touching the stars.
      if (timelapse && previous) {
        if (rating === 5 && previous.rating !== 5) setKeyframe(path, true);
        else if (rating !== 5 && previous.rating === 5) setKeyframe(path, false);
      }
    },
    [photosByPath, timelapse, setKeyframe],
  );
  // A photo's colour label ("" takes it off): shown at once, saved to its .rpd, put back if that fails.
  const updateLabel = useCallback(
    (path: string, label: string) => {
      const previous = photosByPath[path];
      setPhotosByPath((prev) => (prev[path] ? { ...prev, [path]: { ...prev[path], label } } : prev));
      setLabel(path, label).catch((e) => {
        if (previous) setPhotosByPath((prev) => ({ ...prev, [path]: previous }));
        setError(`Couldn't save the colour label: ${e}`);
      });
    },
    [photosByPath],
  );

  // Right-click menus: Delete (move to trash folder) on the filmstrip, Reset
  // adjustments on the loupe. Each asks for a second click before it acts.
  const [menu, setMenu] = useState<{
    x: number;
    y: number;
    items: ContextMenuItem[];
    ask?: boolean;
    header?: (askThen: (q: string, yes: () => void, no?: () => void) => void, close: () => void) => React.ReactNode;
  } | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  // Photos moved out of the folder shown (to the trash folder, or to Unrated)
  // leave the app: the next photo opens if the open one went.
  const dropPhotos = useCallback(
    (moved: string[]) => {
      const gone = new Set(moved);
      if (gone.size === 0) return;
      if (currentPath && gone.has(currentPath)) {
        const i = photos.findIndex((p) => p.path === currentPath);
        const next = photos.slice(i + 1).find((p) => !gone.has(p.path)) ?? photos.slice(0, Math.max(0, i)).reverse().find((p) => !gone.has(p.path));
        setCurrentPath(next?.path ?? null);
      }
      for (const p of gone) {
        sidecarWritten.current.delete(p);
        sidecarOrigin.current.delete(p);
        editLoads.current.delete(p);
        delete histories.current[p];
      }
      const drop = <T,>(m: Record<string, T>): Record<string, T> => {
        if (!moved.some((p) => p in m)) return m;
        const next = { ...m };
        for (const p of gone) delete next[p];
        return next;
      };
      setPhotosByPath(drop);
      setEdits(drop);
      setCurvesByPath(drop);
      setGradeByPath(drop);
      setMixerByPath(drop);
      setProfileByPath(drop);
      setCropByPath(drop);
      setRemovalsByPath(drop);
      setGradientsByPath(drop);
      setCreativeByPath(drop);
      setSelection((prev) => new Set([...prev].filter((p) => !gone.has(p))));
    },
    [currentPath, photos],
  );
  // Undo after a delete: the photos back where they were, with their .xmp and .rpd, and in the film strip.
  const undoTrash = useCallback(async (items: Trashed[]) => {
    setUndoDelete(null);
    const back = await restorePhotos(items).catch((e) => {
      setError(`Couldn't put them back: ${e}`);
      return [] as string[];
    });
    const infos = (await Promise.all(back.map((p) => addPhoto(p).catch(() => null)))).filter((x): x is PhotoInfo => x !== null);
    if (infos.length)
      setPhotosByPath((prev) => {
        const next = { ...prev };
        for (const info of infos) next[info.path] = info;
        return next;
      });
    if (infos[0]) setCurrentPath(infos[0].path);
    setNotice(back.length ? `${back.length === 1 ? baseName(back[0]) : `${back.length} photos`} put back.` : "Nothing to put back (moved or replaced since).");
  }, []);
  // For the keys (Ctrl+Z puts a delete back while its bar is up).
  const undoDeleteRef = useRef(undoDelete);
  undoDeleteRef.current = undoDelete;
  const undoTrashRef = useRef(undoTrash);
  undoTrashRef.current = undoTrash;
  // Photos to `sidecars/trash` (with their .xmp and .rpd; nothing is deleted).
  const trashPaths = useCallback(
    async (paths: string[]) => {
      let items: Trashed[];
      try {
        items = await trashPhotos(paths);
      } catch (e) {
        setError(`Couldn't move to the trash folder: ${e}`);
        return;
      }
      const moved = items.map((t) => t.path);
      if (moved.length === 0) return;
      dropPhotos(moved);
      // The message, with Undo, in its own bar.
      setUndoDelete({ text: `${moved.length === 1 ? baseName(moved[0]) : `${moved.length} photos`} moved to the trash folder (sidecars/trash).`, items });
    },
    [dropPhotos],
  );
  // The Delete key: the selected photos (or the open one) to the trash folder,
  // asked first as on the right-click (in the middle of the window).
  const deleteKey = useRef({ paths: [] as string[], blocked: true });
  deleteKey.current = {
    paths: selection.size > 0 ? photos.filter((p) => selection.has(p.path)).map((p) => p.path) : currentPath ? [currentPath] : [],
    blocked: mode !== "edit" || atHome || cropping || menu !== null,
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Delete" || e.ctrlKey || e.metaKey || e.altKey || exportOpenRef.current) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
      const { paths, blocked } = deleteKey.current;
      if (blocked || paths.length === 0) return;
      e.preventDefault();
      setMenu({
        x: window.innerWidth / 2 - 130,
        y: window.innerHeight / 2 - 60,
        ask: true,
        items: [
          {
            label: paths.length > 1 ? `Delete ${paths.length} photos (move to trash folder)` : "Delete (move to trash folder)",
            icon: <Trash2 size={14} />,
            question: paths.length > 1 ? `Move these ${paths.length} photos to the trash folder?` : "Are you sure? It moves to the trash folder.",
            onConfirm: () => void trashPaths(paths),
          },
        ],
      });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [trashPaths]);
  // Upscale (the photo menu's 1.5x / 2x, upscale.rs): a queue run one photo at a time in the background,
  // so editing carries on; its model is downloaded first if it isn't here (the menu's question says so).
  // Each result is saved beside its original with the original's edit, and stacked on top of it.
  const [upscaleJob, setUpscaleJob] = useState<{ index: number; total: number; name: string; progress: number; what: string } | null>(null);
  const [upscaler, setUpscaler] = useState<UpscalerStatus | null>(null);
  useEffect(() => {
    void upscalerStatus().then(setUpscaler).catch(() => undefined);
  }, []);
  const upscaleQueue = useRef<{ path: string; factor: UpscaleFactor }[]>([]);
  const upscaleBusy = useRef(false);
  const upscaleStopped = useRef(false);
  const upscalePhotosRef = useRef(photosByPath);
  upscalePhotosRef.current = photosByPath;
  const runUpscales = useCallback(async () => {
    if (upscaleBusy.current) return;
    upscaleBusy.current = true;
    upscaleStopped.current = false;
    const made: string[] = [];
    const failed: string[] = [];
    let done = 0;
    try {
      if (!(await upscalerStatus()).installed) {
        setUpscaleJob({ index: 0, total: upscaleQueue.current.length, name: "", progress: 0, what: "downloading the upscaler (RealPLKSR)…" });
        await downloadUpscaler((d, t, checking) =>
          setUpscaleJob((j) => j && { ...j, progress: t > 0 ? d / t : 0, what: checking ? "checking the download…" : `downloading the upscaler (RealPLKSR), ${Math.round(d / 1e6)} of ${Math.round(t / 1e6)} MB…` }),
        );
        setUpscaler(await upscalerStatus());
      }
      while (upscaleQueue.current.length > 0 && !upscaleStopped.current) {
        const { path, factor } = upscaleQueue.current.shift()!;
        setUpscaleJob({ index: done + 1, total: done + 1 + upscaleQueue.current.length, name: baseName(path), progress: 0, what: "starting…" });
        try {
          const m = await upscalePhoto(path, factor, Object.keys(upscalePhotosRef.current), (progress, what) =>
            setUpscaleJob((j) => j && { ...j, progress, what: what.replace(/^./, (c) => c.toLowerCase()) }),
          );
          const added = await addPhoto(m.path);
          setPhotosByPath((prev) => ({ ...prev, [added.path]: added }));
          made.push(m.path);
        } catch (e) {
          if (String(e) === "cancelled") break;
          failed.push(`${baseName(path)}: ${e}`);
        }
        done++;
      }
    } catch (e) {
      if (String(e) !== "cancelled") failed.push(String(e));
    } finally {
      upscaleBusy.current = false;
      upscaleQueue.current = [];
      setUpscaleJob(null);
      void releaseUpscaler().catch(() => undefined);
    }
    if (failed.length > 0) setError(`Upscale didn't finish: ${failed.join("; ")}`);
    if (made.length > 0)
      setNotice(made.length === 1 ? `Upscaled: saved as ${baseName(made[0])}, stacked on its original, with its edit.` : `${made.length} photos upscaled and stacked on their originals, with their edits.`);
    else if (upscaleStopped.current && failed.length === 0) setNotice("Upscale stopped: nothing was saved.");
  }, []);
  const queueUpscale = useCallback(
    (paths: string[], factor: UpscaleFactor) => {
      // Edits not yet in their .rpd (written up to 400 ms after a change) are written now: each
      // result's .rpd is copied from its original's once the result is made.
      sidecarSave.current();
      upscaleQueue.current.push(...paths.map((path) => ({ path, factor })));
      setUpscaleJob((j) => j && { ...j, total: j.index + upscaleQueue.current.length });
      void runUpscales();
    },
    [runUpscales],
  );
  const stopUpscale = useCallback(() => {
    upscaleStopped.current = true;
    upscaleQueue.current = [];
    void cancelUpscale().catch(() => undefined);
    void cancelUpscalerDownload().catch(() => undefined);
  }, []);
  // A photo's menu (the loupe's photo, or one in the filmstrip or library): Reset
  // adjustments (greyed out when there's nothing to reset), then Delete. In the
  // filmstrip and library, a photo in a selection of several acts on the selection.
  const openPhotoMenu = useCallback(
    async (path: string, x: number, y: number, withSelection: boolean) => {
      const paths = withSelection && selection.size > 1 && selection.has(path) ? photos.filter((p) => selection.has(p.path)).map((p) => p.path) : [path];
      const many = paths.length > 1;
      // Photos not opened this session: read their saved edits first, so Reset knows.
      await Promise.all(paths.map((p) => ensureEditLoaded(p, true)));
      const hasEdit = (p: string) =>
        Object.values(snapshotOf(p)).some((v) => v !== undefined && !(Array.isArray(v) && v.length === 0) && !(typeof v === "object" && !Array.isArray(v) && Object.keys(v).length === 0));
      const edited = paths.filter(hasEdit);
      // Stars and pick, first: for the photo, or every photo in the selection. A photo
      // that's no longer rated by it (no stars, not picked: Cull's rule) in an
      // organised shoot's Rated folder is asked about, then moved to Unrated.
      const shown = photosByPath[path];
      const setFlags = (change: { rating?: number; pick?: boolean }, askThen: (q: string, yes: () => void, no?: () => void) => void, close: () => void) => {
        const before = paths.map((p) => ({ path: p, rating: photosByPath[p]?.rating ?? 0, pick: photosByPath[p]?.pick ?? false }));
        const next = before.map((b) => ({ path: b.path, rating: change.rating ?? b.rating, pick: change.pick ?? b.pick }));
        const inRated = (p: string) => /[\\/]rated$/i.test(p.replace(/[\\/][^\\/]*$/, ""));
        const leaving = next.filter((f) => f.rating < 1 && !f.pick && inRated(f.path));
        if (leaving.length === 0) {
          for (const f of next) updateFlags(f.path, f.rating, f.pick);
          close();
          return;
        }
        // The change is made, then asked about; No (or closing the question) undoes it.
        for (const f of next) updateFlags(f.path, f.rating, f.pick);
        askThen(
          leaving.length === 1
            ? `${next.length === 1 ? "This photo" : baseName(leaving[0].path)} is now unrated and unpicked. This will move it to the Unrated folder. Are you sure?`
            : `${leaving.length} photos are now unrated and unpicked. This will move them to the Unrated folder. Are you sure?`,
          () =>
            void (async () => {
              try {
                await Promise.all(next.map((f) => setRatingAndPick(f.path, f.rating, f.pick)));
                const moved = await moveToUnrated(leaving.map((f) => f.path));
                if (!moved.length) return;
                // Rated view: they leave it. All view: the folder is read again (their paths changed).
                if (viewOf(folder, folderViewsState) === "rated") dropPhotos(moved);
                else if (folder) await loadFolder(folder, true);
                setNotice(`${moved.length === 1 ? baseName(moved[0]) : `${moved.length} photos`} moved to Unrated.`);
              } catch (e) {
                setError(`Couldn't move to Unrated: ${e}`);
              }
            })(),
          () => {
            for (const b of before) updateFlags(b.path, b.rating, b.pick);
          },
        );
      };
      // The colour label: for the photo, or every photo in the selection. The one it has
      // already takes it off again (as None does).
      const setLabels = (label: string, close: () => void) => {
        for (const p of paths) updateLabel(p, label);
        close();
      };
      const shownLabel = shown?.label ?? "";
      const header = (askThen: (q: string, yes: () => void, no?: () => void) => void, close: () => void) => (
        <>
        <div className="ctxmenu__flags ctxmenu__flags--joined" title={paths.length > 1 ? `Stars and pick for the ${paths.length} photos` : "Stars and pick"}>
          {[0, 1, 2, 3, 4, 5].map((n) => (
            <button
              key={n}
              type="button"
              className={`ctxmenu__star${n > 0 && (shown?.rating ?? 0) >= n ? " ctxmenu__star--on" : ""}${n === 0 ? " ctxmenu__star--none" : ""}`}
              title={n === 0 ? "No stars" : `${n} star${n === 1 ? "" : "s"}`}
              onClick={() => setFlags({ rating: n }, askThen, close)}
            >
              {n === 0 ? "0" : <Star size={14} fill={(shown?.rating ?? 0) >= n ? "currentColor" : "none"} />}
            </button>
          ))}
          <button
            type="button"
            className={`ctxmenu__pick${shown?.pick ? " ctxmenu__pick--on" : ""}`}
            title={shown?.pick ? "Picked: click to untick" : "Pick"}
            onClick={() => setFlags({ pick: !shown?.pick }, askThen, close)}
          >
            <Check size={14} />
          </button>
        </div>
        <div className="ctxmenu__labels" title={paths.length > 1 ? `Colour label for the ${paths.length} photos` : "Colour label"}>
          {LABELS.map((l) => (
            <button
              key={l.name}
              type="button"
              className={`ctxmenu__label${shownLabel === l.name ? " ctxmenu__label--on" : ""}`}
              style={{ ["--label-colour" as string]: l.colour }}
              title={`${l.name}${l.key ? ` (${l.key})` : ""}${shownLabel === l.name ? ": click to take it off" : ""}`}
              onClick={() => setLabels(shownLabel === l.name ? "" : l.name, close)}
            />
          ))}
          <button type="button" className="ctxmenu__label ctxmenu__label--none" title="No colour label" onClick={() => setLabels("", close)}>
            None
          </button>
        </div>
        </>
      );
      setMenu({
        x,
        y,
        header,
        items: [
          {
            label: many ? `Reset adjustments on ${paths.length} photos${edited.length ? "" : " (none yet)"}` : `Reset adjustments${edited.length ? "" : " (none yet)"}`,
            icon: <RotateCcw size={14} />,
            disabled: edited.length === 0,
            question: many ? `Reset every adjustment on these ${paths.length} photos?` : "Are you sure? Every adjustment is reset.",
            onConfirm: () => {
              // One undo step per photo (Ctrl+Z on a photo brings its edit back).
              for (const p of edited) {
                record(p, null);
                restore(p, {});
              }
              markReady(edited, false);
              // Their thumbnails back to the camera's picture, as an unedited photo has after a reopen.
              for (const p of edited) liveThumbs.current.delete(p);
              void cameraThumbs(edited)
                .then((list) => setPhotosByPath((prev) => {
                  const next = { ...prev };
                  for (const [p, thumb] of list) if (next[p]) next[p] = { ...next[p], thumbBase64: thumb };
                  return next;
                }))
                .catch(() => undefined);
              setNotice(
                many
                  ? keyLabel(`Adjustments reset on ${edited.length} photo${edited.length === 1 ? "" : "s"} (Ctrl+Z on a photo brings its edit back).`)
                  : keyLabel(`Adjustments reset${path === currentPath ? "" : ` on ${baseName(path)}`} (Ctrl+Z brings them back).`),
              );
            },
          },
          // Not for a FITS stack (stretch it, then upscale Stretch's TIFF): hidden, as astro's rules hide
          // rather than grey out.
          ...(paths.some((p) => /\.(fits?|fts)$/i.test(p))
            ? []
            : [
                {
                  // A bigger copy of the original (before edits), saved beside it and stacked on top, with
                  // its edit: a RAW as a DNG, a TIFF as a 16-bit TIFF, a JPEG as a JPEG (upscale.rs).
                  label: many ? `Upscale ${paths.length} photos` : "Upscale",
                  icon: <Maximize2 size={14} />,
                  question: "",
                  onConfirm: () => undefined,
                  choices: (["1.5", "2"] as UpscaleFactor[]).map((f) => {
                    const what = many ? `these ${paths.length} photos` : "this photo";
                    const download = upscaler && !upscaler.installed ? ` The first time downloads the upscaler (RealPLKSR, MIT licence, ${Math.round(upscaler.download_bytes / 1e6)} MB).` : "";
                    return {
                      label: `${f}x`,
                      title: `${f} times as wide and high: a new file beside the original (a RAW becomes a DNG), stacked on top, with its edit`,
                      question: `Upscale ${what} to ${f}x? A new file is saved beside ${many ? "each" : "it"}, stacked on top.${download}`,
                      onConfirm: () => queueUpscale(paths, f),
                    };
                  }),
                },
              ]),
          {
            label: many ? `Delete ${paths.length} photos (move to trash folder)` : "Delete (move to trash folder)",
            icon: <Trash2 size={14} />,
            question: many ? `Move these ${paths.length} photos to the trash folder?` : "Are you sure? It moves to the trash folder.",
            onConfirm: () => void trashPaths(paths),
          },
        ],
      });
    },
    [ensureEditLoaded, snapshotOf, selection, photos, record, restore, currentPath, trashPaths, photosByPath, updateFlags, updateLabel, folder, folderViewsState, dropPhotos, loadFolder, upscaler, queueUpscale],
  );
  // Right-click on the Stretch picture (Chris, 8 Dec): Reset all adjustments, every group back to how a
  // stack starts (HOO again for a dual-band one), asked first as every menu item is.
  const openStretchMenu = useCallback(
    (x: number, y: number) => {
      const here = stretchPath;
      const dual = stretchDualBand?.for === here && stretchDualBand.dual;
      setMenu({
        x,
        y,
        items: [
          {
            label: "Reset all adjustments",
            icon: <RotateCcw size={14} />,
            question: "Reset all adjustments?",
            onConfirm: () => {
              setStretch({ ...STRETCH_NEUTRALS });
              // The type back to the stack's own (Broadband | HO | SHO), HO's look Hubble HOO.
              setStretchChoices({ ...STRETCH_CHOICES, ...lastRcTools(), palette: dual ? "hubble" : "natural" });
              setStretchPreset("linked");
            },
          },
        ],
      });
    },
    [stretchSource, currentPath, stretchDualBand, setStretchPreset],
  );
  const openLoupeMenu = useCallback(
    (x: number, y: number) => {
      if (currentPath) void openPhotoMenu(currentPath, x, y, false);
    },
    [currentPath, openPhotoMenu],
  );
  // A right-click on a bottom-panel group: Reset its settings (asked first), for the open photo.
  // Its sliders back to their neutral (White balance to as shot), and Curves, Mixer and Grade to none.
  const resetPanel = useCallback(
    (name: string) => {
      if (!currentPath) return;
      const path = currentPath;
      // Depth has nothing in the edit: its picture off, and the scope as it starts.
      if (name === "Depth") {
        setCreativeShowDepth(false);
        setCreativeScopeDocked(true);
        setScopeKey((k) => k + 1);
        return;
      }
      const ids = (group: string) => SLIDER_GROUPS.find((g) => g.name === group)?.sliders.map((d) => d.id) ?? [];
      const sliders =
        name === "Curves"
          ? ids("Parametric")
          : name === "Effects"
            ? [...ids("Effects"), ...ids("Legacy vignette")]
            : name === "Sharpen"
              ? [...ids("Sharpen"), ...ids("Legacy noise")]
            : name === "Definition"
              ? [...ids("Definition"), ...ids("Black and white")]
            : name === "Keystone"
              ? [...ids("Keystone"), "autoTransform"]
              : ids(name);
      record(path, null);
      if (sliders.length)
        setEdits((prev) => {
          const e = { ...(prev[path] ?? {}) } as Record<string, number>;
          for (const id of sliders) delete e[id];
          return withEntry(prev, path, Object.keys(e).length ? (e as Adjustments) : undefined);
        });
      if (name === "Curves") setCurvesByPath((prev) => withEntry(prev, path, undefined));
      if (name === "Mixer") setMixerByPath((prev) => withEntry(prev, path, undefined));
      if (name === "Grade") setGradeByPath((prev) => withEntry(prev, path, undefined));
      if (name === "Bokeh") setCreativeByPath((prev) => withEntry(prev, path, withBokeh(prev[path], DEFAULT_BOKEH)));
      if (name === "Mist") setCreativeByPath((prev) => withEntry(prev, path, withMist(prev[path], DEFAULT_MIST)));
      if (name === "Relight") setCreativeByPath((prev) => withEntry(prev, path, withRelight(prev[path], DEFAULT_RELIGHT)));
    },
    [currentPath, record],
  );
  const openPanelMenu = useCallback(
    (name: string, x: number, y: number) => {
      // Not with a mask tool open: the panel's sliders are the picked mask's then.
      if (!currentPath || maskModeRef.current) return;
      setMenu({
        x,
        y,
        items: [
          {
            label: `Reset ${name} settings`,
            icon: <RotateCcw size={14} />,
            question: `Reset ${name} settings on this photo?`,
            onConfirm: () => resetPanel(name),
          },
        ],
      });
    },
    [currentPath, resetPanel],
  );
  // The filmstrip and the library: the photo, or the selection it's part of.
  const openLibraryMenu = useCallback((path: string, x: number, y: number) => void openPhotoMenu(path, x, y, true), [openPhotoMenu]);


  // Held keys that adjust something other than a plain slider: the Mixer's
  // picked band (mixerHue / Sat / Lum) and Grade's picked range (gradeHue,
  // gradeSat, gradeLum) plus Blending and Pivot. `steps` up (+) or down (-).
  const adjustHeld = useCallback(
    (target: string, steps: number, coarse: boolean, reset = false) => {
      if (!currentPath) return;
      if (target.startsWith("creative:")) {
        creativeAdjust.current?.(target, steps, coarse, reset);
        return;
      }
      // Timelapse's Ramp group: the sequence's settings, not the photo's edit.
      if (target.startsWith("ramp:")) {
        rampAdjust.current(target, steps, coarse, reset);
        return;
      }
      const path = currentPath;
      const step = coarse ? 5 : 1;
      const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
      const band = MIXER_HOLD[target];
      if (band) {
        record(path, "mixer");
        setMixerByPath((prev) => {
          const m = prev[path] ?? DEFAULT_MIXER;
          const b = m[picks.mixerBand];
          const v = reset ? 0 : clamp(b[band] + steps * step, -100, 100);
          return { ...prev, [path]: { ...m, [picks.mixerBand]: { ...b, [band]: v } } };
        });
        return;
      }
      if (target.startsWith("grade")) {
        record(path, "grade");
        setGradeByPath((prev) => {
          const g = prev[path] ?? DEFAULT_GRADE;
          const r = g[picks.gradeRange];
          if (target === "gradeBlending") return { ...prev, [path]: { ...g, blending: reset ? DEFAULT_GRADE.blending : clamp(g.blending + steps * step, 0, 100) } };
          if (target === "gradeBalance") return { ...prev, [path]: { ...g, balance: reset ? DEFAULT_GRADE.balance : clamp(g.balance + steps * step, -100, 100) } };
          if (target === "gradeLum") return { ...prev, [path]: { ...g, [picks.gradeRange]: { ...r, lum: reset ? 0 : clamp(r.lum + steps * step, -100, 100) } } };
          // The wheel: hue round (2 degrees a step, 10 with Ctrl), saturation out (1 / 5 a step).
          let hue = Math.atan2(-r.y, r.x);
          let sat = Math.hypot(r.x, r.y);
          if (reset) sat = 0;
          else if (target === "gradeHue") hue += (steps * (coarse ? 10 : 2) * Math.PI) / 180;
          else sat = clamp(sat + (steps * step) / 100, 0, 1);
          const x = Math.round(sat * Math.cos(hue) * 1000) / 1000;
          const y = Math.round(-sat * Math.sin(hue) * 1000) / 1000;
          return { ...prev, [path]: { ...g, [picks.gradeRange]: { ...r, x, y } } };
        });
      }
    },
    [currentPath, record, picks],
  );

  // Latest state for the keyboard handlers, which are registered once.
  // Export's dialog is open, in front: the shortcuts are off (set once `exporter` is made, below).
  const exportOpenRef = useRef(false);
  const live = useRef({ photos, currentIndex, currentPhoto, values: panelValues, neutrals: panelNeutrals, held, setSlider, updateFlags, updateLabel, stepHistory, home, selectedPanel, picks, adjustHeld, cropping, mode, copySettings, pasteSettings, removeByWords, defOf, noCopyPaste: hidden("copyPaste"), maskMode, toggleRemoving, hasSubjectMask: subjectIndex >= 0 && !hidden("peopleMask"), creativeShown, creativePanel, bokeh: creative.bokeh, relight: creative.relight, selectedLight, tifLayersOn: Boolean(tifLayers), astroMode: astro, timelapseOn: timelapse, homeForeign, toggleKeyframe: tl.toggleKeyframe, toggleBw });
  live.current = { photos, currentIndex, currentPhoto, values: panelValues, neutrals: panelNeutrals, held, setSlider, updateFlags, updateLabel, stepHistory, home, selectedPanel, picks, adjustHeld, cropping, mode, copySettings, pasteSettings, removeByWords, defOf, noCopyPaste: hidden("copyPaste"), maskMode, toggleRemoving, hasSubjectMask: subjectIndex >= 0 && !hidden("peopleMask"), creativeShown, creativePanel, bokeh: creative.bokeh, relight: creative.relight, selectedLight, tifLayersOn: Boolean(tifLayers), astroMode: astro, timelapseOn: timelapse, homeForeign, toggleKeyframe: tl.toggleKeyframe, toggleBw };

  // The next / previous photo (←/→, and a swipe on a touch screen: Viewer's onSwipe).
  const goToPhoto = useCallback((delta: number) => {
    const { photos, currentIndex } = live.current;
    if (photos.length === 0) return;
    const next = Math.min(photos.length - 1, Math.max(0, currentIndex + delta));
    setCurrentPath(photos[next].path);
    // Another picture picked: Stretch works on it, not a FITS opened or kept for the last one, and
    // its own Ha partner (if any) is found again.
    setStretchSource(null);
    setStretchChoices((c) => (c.haPath ? { ...c, haPath: null } : c));
  }, []);

  useEffect(() => {
    const goTo = goToPhoto;

    // A letter pressed and released without adjusting anything is a tap (in
    // Grade: H held with the arrows = Hue, H tapped = Highlights).
    const tap = { code: "", used: false };
    // A pick letter pressed and not yet released (picks happen on release).
    let pendingPick = "";
    // Holding ← / → steps through the photos on the key's auto-repeat (Chris, 16 Dec: it went on after
    // the key was let go). A repeat that waited in the queue while the app was busy (older than
    // STEP_STALE_MS when it's handled) is dropped, so stepping stops when the key is let go; Esc, or
    // letting go, stops a held arrow until it's pressed again.
    let stepStopped = false;
    const STEP_STALE_MS = 150;
    const stale = (e: KeyboardEvent) => {
      const age = performance.now() - e.timeStamp;
      // A browser whose timeStamp isn't on performance.now()'s clock: never treated as stale.
      return age > STEP_STALE_MS && age < 60_000;
    };

    // A tap: pick something in the selected panel with this letter (its
    // band, range or channel). Panels themselves change only with Shift.
    function tapped(code: string) {
      const selected = live.current.creativeShown ? null : live.current.selectedPanel;
      const pick = selected ? tapPick(selected, code) : undefined;
      if (pick) setPicks((prev) => ({ ...prev, ...pick }));
    }

    function onKeyDown(e: KeyboardEvent) {
      if (live.current.mode !== "edit" || exportOpenRef.current) return;
      // The home screen over another mode's folder: no key reaches that folder's photo, and Escape doesn't
      // open it in this mode (TerminalPrompt has its own keys).
      if (live.current.homeForeign) return;
      if (e.key === "Escape") stepStopped = true;
      const { held, values, neutrals, currentPhoto, setSlider, updateFlags, updateLabel, stepHistory } = live.current;

      // Undo: Ctrl+Z. Redo: Ctrl+Shift+Z (or Ctrl+Y). Not while typing in a box (a slider, tick box or
      // button keeps the focus after a click but isn't one: Straighten's slider swallowed Ctrl+Z).
      if ((e.ctrlKey || e.metaKey) && (e.code === "KeyZ" || e.code === "KeyY")) {
        const t = e.target as HTMLElement | null;
        const typing =
          t &&
          ((t.tagName === "INPUT" && !["range", "checkbox", "radio", "button", "submit", "color"].includes((t as HTMLInputElement).type)) ||
            t.tagName === "TEXTAREA" ||
            t.isContentEditable);
        if (typing) return;
        e.preventDefault();
        // Just after a delete (its Undo bar up): Ctrl+Z puts the photos back.
        const deleted = undoDeleteRef.current;
        if (deleted && e.code === "KeyZ" && !e.shiftKey) {
          void undoTrashRef.current(deleted.items);
          return;
        }
        stepHistory(e.code === "KeyY" || e.shiftKey ? "redo" : "undo");
        return;
      }

      // Ctrl+A: select every photo shown (filmstrip or library), as in Lightroom. Not while typing.
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.code === "KeyA") {
        const t = e.target as HTMLElement | null;
        if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
        if (live.current.home) return;
        e.preventDefault();
        setSelection(new Set(live.current.photos.map((p) => p.path)));
        return;
      }

      // Ctrl+E: remove something by saying what it is (the whole photo selected).
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.code === "KeyE") {
        const t = e.target as HTMLElement | null;
        if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
        if (live.current.home || !live.current.currentPhoto) return;
        e.preventDefault();
        void live.current.removeByWords();
        return;
      }

      // Copy settings: Ctrl+Shift+C (the ticked groups). Paste to this photo: Ctrl+Shift+V.
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && !e.altKey && (e.code === "KeyC" || e.code === "KeyV")) {
        const t = e.target as HTMLElement | null;
        if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
        if (live.current.home || live.current.noCopyPaste) return;
        e.preventDefault();
        if (e.code === "KeyC") live.current.copySettings();
        else live.current.pasteSettings("selected");
        return;
      }

      // Holding a slider key: the OS auto-repeats it, but only the arrows
      // should repeat, so swallow repeats of letters.
      if (e.repeat && e.code.startsWith("Key")) {
        e.preventDefault();
        return;
      }

      // Panels: Shift + a panel's letter selects it, from anywhere (Shift + G:
      // Grade, even in the Mixer where G is Green); again, or Esc, deselects.
      // Plain letters only work inside the selected panel: tap to pick
      // something there (a band, range, channel), hold to adjust.
      if (e.code.startsWith("Key") && !e.ctrlKey && !e.metaKey && !e.altKey && !live.current.home) {
        // Creative showing: its own panels and sliders.
        const creativeOn = live.current.creativeShown;
        const selected = creativeOn ? live.current.creativePanel : live.current.selectedPanel;
        if (e.shiftKey) {
          // Timelapse: Shift + A selects the Ramp group (R is Crop's; no Edit group uses A).
          if (!creativeOn && live.current.timelapseOn && e.code === `Key${RAMP_KEY}`) {
            e.preventDefault();
            setSelectedPanel(selected === RAMP_GROUP ? null : RAMP_GROUP);
            return;
          }
          const panel = creativeOn ? creativePanelForKey(e.code) : panelForKey(e.code);
          // People Mask only shows with a subject mask on the photo.
          if (panel === "People Mask" && !live.current.hasSubjectMask) return;
          if (panel) {
            e.preventDefault();
            (creativeOn ? setCreativePanel : setSelectedPanel)(panel === selected ? null : panel);
          } else if (e.code === "KeyL" && live.current.tifLayersOn) {
            // Shift + L: astro's TIF layers panel open and shut (only on Stretch's layered TIFF; no
            // Edit panel's letter is L). Not while typing in a box.
            const t = e.target as HTMLElement | null;
            const typing =
              t &&
              ((t.tagName === "INPUT" && !["range", "checkbox", "radio", "button", "submit", "color"].includes((t as HTMLInputElement).type)) ||
                t.tagName === "TEXTAREA" ||
                t.isContentEditable);
            if (typing) return;
            e.preventDefault();
            setTifPanel((o) => !o);
          } else if (e.code === "KeyR" && live.current.currentPhoto) {
            // Shift + R: Crop on and off from anywhere, also in a panel that uses R itself (no panel's
            // letter is R).
            e.preventDefault();
            setRemoving(false);
            setGradientTool(false);
            setCropping((c) => !c);
          }
          return;
        }
        if (selected === RAMP_GROUP && !creativeOn) {
          // The Ramp group's sliders: held the same way, adjusted through adjustHeld ("ramp:" ids).
          const def = RAMP_SLIDERS.find((d) => d.code === e.code);
          if (def && !live.current.maskMode) {
            e.preventDefault();
            tap.code = e.code;
            tap.used = false;
            setHeld({ sliderId: def.id, code: e.code });
            return;
          }
        } else if (!creativeOn && selected === "Definition" && e.code === "KeyB" && !live.current.maskMode && !held) {
          // Definition: B is the BW button (Chris, 24 Dec). Not while typing in a box. Erase, while open, takes B
          // first (its own key); a mask tool open has no black and white.
          const t = e.target as HTMLElement | null;
          const typing =
            t &&
            ((t.tagName === "INPUT" && !["range", "checkbox", "radio", "button", "submit", "color"].includes((t as HTMLInputElement).type)) ||
              t.tagName === "TEXTAREA" ||
              t.isContentEditable);
          if (typing) return;
          e.preventDefault();
          live.current.toggleBw();
          return;
        } else if (selected) {
          const heldAny = creativeOn ? creativeHold(selected, e.code, live.current.bokeh, live.current.relight, live.current.selectedLight) : holdTarget(selected, e.code, live.current.picks);
          // Astro-only sliders (Cast) take no key outside astro mode.
          const held0 = heldAny && ASTRO_SLIDERS.has(heldAny) && !live.current.astroMode ? undefined : heldAny;
          // A mask tool open: only the sliders masks have can be held.
          // Black and white: nothing for the photo's own colour sliders to do (greyed out).
          const target = held0 && (live.current.maskMode ? isMaskSlider(held0) : !(live.current.values.bw && BW_OFF.has(held0))) ? held0 : undefined;
          if (target) {
            // Held = adjust it; a quick tap with no adjusting = the pick with
            // this letter in the panel, if it has one (see onKeyUp).
            e.preventDefault();
            tap.code = e.code;
            tap.used = false;
            setHeld({ sliderId: target, code: e.code });
            return;
          }
          if (!creativeOn && tapPick(selected, e.code)) {
            // Picks something in the panel (a band, range, channel) on release.
            e.preventDefault();
            pendingPick = e.code;
            return;
          }
        }
      }

      // Photos: ←/→ (below), or Shift + ↑/↓ (↑ previous, ↓ next; the filmstrip
      // runs top to bottom). Plain ↑/↓ only adjust a held slider.
      if (e.shiftKey && e.key.startsWith("Arrow") && !held) {
        e.preventDefault();
        if (live.current.home) return;
        goTo(e.key === "ArrowDown" || e.key === "ArrowRight" ? 1 : -1);
        return;
      }

      if (e.key === "ArrowUp" || e.key === "ArrowDown") {
        e.preventDefault();
        // On the home screen ↑/↓ move through the prompt's choices (TerminalPrompt).
        if (live.current.home) return;
        const direction = e.key === "ArrowUp" ? 1 : -1;
        if (held) {
          const def = live.current.defOf(held.sliderId);
          // Plain: the small step (0.05 stop of exposure, 1 elsewhere). Ctrl: the big jump (1/3 stop, 5).
          tap.used = true;
          if (def) setSlider(def.id, nudge(def, values[def.id], direction, e.ctrlKey || e.metaKey));
          else live.current.adjustHeld(held.sliderId, direction, e.ctrlKey || e.metaKey);
        }
        // With no slider held, ↑/↓ do nothing (photos are Shift + arrows).
        return;
      }

      if (held && e.key === "Backspace") {
        e.preventDefault();
        tap.used = true;
        if (live.current.defOf(held.sliderId)) setSlider(held.sliderId, neutrals[held.sliderId]);
        else live.current.adjustHeld(held.sliderId, 0, false, true);
        return;
      }

      // ←/→ change photo too (not while a slider letter is held, nor on the home screen).
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        e.preventDefault();
        if (!e.repeat) stepStopped = false;
        else if (stepStopped || stale(e)) return;
        if (!held && !live.current.home) goTo(e.key === "ArrowRight" ? 1 : -1);
        return;
      }

      // F: full frame on and off (no panel uses F; Shift+F is Fine tuning).
      if (e.code === "KeyF" && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && !live.current.home && !live.current.cropping) {
        e.preventDefault();
        setFullFrame((f) => !f);
        return;
      }

      // K: timelapse's keyframe mark on the frame on screen, on and off (no Edit key uses K outside W/B,
      // which takes it first, above, while selected).
      if (e.code === "KeyK" && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && live.current.timelapseOn && !live.current.home && live.current.currentPhoto) {
        e.preventDefault();
        live.current.toggleKeyframe(live.current.currentPhoto.path);
        return;
      }

      // E: Erase on and off (box tool, nothing typed: B then switches to the brush; Ctrl+E is "remove
      // by words", which opens it ready to type). As with R, a panel that uses E takes it first, above.
      if (e.code === "KeyE" && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && !live.current.home && live.current.currentPhoto) {
        e.preventDefault();
        void live.current.toggleRemoving();
        return;
      }

      // M: Masks on and off; Q: Patch on and off (Lightroom's key for its healing tool; P is Pick). As
      // with R, a panel that uses the letter itself takes it first, above.
      if ((e.code === "KeyM" || e.code === "KeyQ") && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && !live.current.home && live.current.currentPhoto) {
        e.preventDefault();
        setCropping(false);
        setRemoving(false);
        if (e.code === "KeyM") setGradientTool((t) => !t);
        else {
          setGradientTool(false);
          setPatchTool((t) => !t);
        }
        return;
      }

      // R: Crop on and off, as in Lightroom (a panel that uses R itself, e.g. the
      // Mixer's Red, takes it first, above).
      if (e.code === "KeyR" && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && !live.current.home && live.current.currentPhoto) {
        e.preventDefault();
        setRemoving(false);
        setGradientTool(false);
        setCropping((c) => !c);
        return;
      }

      if (e.key === "Enter" && live.current.cropping) {
        // Crop: Enter is Done.
        e.preventDefault();
        setCropping(false);
        return;
      }

      // (Remove's found objects take Tab first: it steps through them.)
      if (e.key === "Tab" && !e.defaultPrevented) {
        e.preventDefault();
        setPanelVisible((v) => !v);
        return;
      }

      if (e.key === "Escape") {
        setHeld(null);
        setHome(false);
        setSelectedPanel(null);
        setCreativePanel(null);
        setCropping(false);
        setFullFrame(false);
        return;
      }

      // Culling keys, same behaviour as RapidCulling.
      if (!currentPhoto || held) return;
      const { path, rating, pick } = currentPhoto;
      // Number-pad digits belong to Curves (1/5/9 + arrows), so ratings are top-row only.
      if (e.key >= "0" && e.key <= "5" && !e.shiftKey && !e.altKey && !e.code.startsWith("Numpad")) {
        updateFlags(path, Number(e.key), pick);
      } else if (labelForKey(e.key) && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey && !e.code.startsWith("Numpad")) {
        // 6-9: a colour label (again takes it off), top row only as the stars are.
        const label = labelForKey(e.key) ?? "";
        updateLabel(path, currentPhoto.label === label ? "" : label);
      } else if (e.code === "KeyP") {
        const nextPick = !pick;
        updateFlags(path, nextPick && rating === -1 ? 0 : rating, nextPick);
      } else if (e.code === "KeyX") {
        if (rating === -1) updateFlags(path, 0, pick);
        else updateFlags(path, -1, false);
      }
    }

    function onKeyUp(e: KeyboardEvent) {
      if (live.current.mode !== "edit" || exportOpenRef.current) return;
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") stepStopped = true;
      // A panel letter takes effect when it's let go.
      if (pendingPick === e.code) {
        pendingPick = "";
        tapped(e.code);
      }
      if (live.current.held?.code === e.code) {
        setHeld(null);
        // A quick tap that adjusted nothing: switch to the panel with this letter.
        if (tap.code === e.code && !tap.used) tapped(e.code);
        tap.code = "";
      }
      // Stop Alt from focusing the (non-existent) window menu on Windows.
      if (e.key === "Alt") e.preventDefault();
    }

    // If the window loses focus mid-hold, the keyup never arrives - release
    // so the slider can't get stuck "held".
    function onBlur() {
      setHeld(null);
    }

    // Scroll wheel / touchpad while holding a slider's key: up raises it, down
    // lowers it (Ctrl: the big step, as with the arrows). A mouse wheel moves one
    // step per notch; a touchpad's smooth scrolling is added up into steps.
    const TOUCHPAD_PX_PER_STEP = 24;
    const wheel = { sliderId: "", value: 0, at: 0, travel: 0 };
    function onWheel(e: WheelEvent) {
      if (live.current.mode !== "edit" || exportOpenRef.current) return;
      const { held, values, setSlider } = live.current;
      if (!held) return;
      e.preventDefault();
      const def = live.current.defOf(held.sliderId) ?? null;
      const now = performance.now();
      // Carry on from our own last value while scrolling: re-renders lag behind a fast touchpad.
      if (wheel.sliderId !== held.sliderId || now - wheel.at > 300) {
        wheel.sliderId = held.sliderId;
        wheel.value = def ? values[def.id] : 0;
        wheel.travel = 0;
      }
      wheel.at = now;
      let steps: number;
      const notch = e.deltaMode !== 0 || (Math.abs(e.deltaY) >= 50 && Number.isInteger(e.deltaY));
      if (notch) {
        steps = -Math.sign(e.deltaY);
      } else {
        wheel.travel -= e.deltaY;
        steps = Math.trunc(wheel.travel / TOUCHPAD_PX_PER_STEP);
        wheel.travel -= steps * TOUCHPAD_PX_PER_STEP;
      }
      if (steps === 0) return;
      const direction = steps > 0 ? 1 : -1;
      tap.used = true;
      if (!def) {
        live.current.adjustHeld(held.sliderId, steps, e.ctrlKey || e.metaKey);
        return;
      }
      for (let i = 0; i < Math.abs(steps); i++) wheel.value = nudge(def, wheel.value, direction, e.ctrlKey || e.metaKey);
      setSlider(def.id, wheel.value);
    }

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    window.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("wheel", onWheel);
    };
  }, []);

  // The Mac menu bar's Edit items (src-tauri/src/macmenu.rs; other systems have no menu bar): Undo,
  // Redo, Copy, Paste and Select All (Chris, 16 + 19 Dec 2026). In Edit, on the photos, Undo/Redo
  // step the photo's edits (as ⌘Z / ⇧⌘Z do), Copy opens the Copy settings menu (as the Copy button
  // does), Paste pastes the adjustments to the selected photos (as the Paste button and ⇧⌘V do),
  // Select All selects the photos. Typing in a box, or anywhere else (the home screen, Cull, Retouch,
  // Export's dialog), they are the system's own text actions. ⇧⌘C / ⇧⌘V have no menu items: the
  // page's own keys do them.
  // A key the page already handled isn't done again by the menu.
  useEffect(() => {
    if (!IS_MAC || isStreaming) return;
    const handled = { code: "", shift: false, at: 0 };
    function onKeyHandled(e: KeyboardEvent) {
      if (e.defaultPrevented && e.metaKey) Object.assign(handled, { code: e.code, shift: e.shiftKey, at: performance.now() });
    }
    const keyOf: Record<string, [string, boolean]> = {
      undo: ["KeyZ", false],
      redo: ["KeyZ", true],
      copy: ["KeyC", false],
      paste: ["KeyV", false],
      "select-all": ["KeyA", false],
    };
    function onMenu(id: string) {
      const key = keyOf[id];
      if (!key) return;
      if (handled.code === key[0] && handled.shift === key[1] && performance.now() - handled.at < 500) return;
      const t = document.activeElement as HTMLElement | null;
      const typing =
        !!t &&
        ((t.tagName === "INPUT" && !["range", "checkbox", "radio", "button", "submit", "color"].includes((t as HTMLInputElement).type)) ||
          t.tagName === "TEXTAREA" ||
          t.isContentEditable);
      if (id === "undo" || id === "redo") {
        // As before 16 Dec (PR 29): the home screen counts as on the photos for Undo/Redo.
        if (live.current.mode !== "edit" || exportOpenRef.current || typing) {
          document.execCommand(id);
          return;
        }
        // Just after a delete (its Undo bar up): Undo puts the photos back.
        const deleted = undoDeleteRef.current;
        if (deleted && id === "undo") void undoTrashRef.current(deleted.items);
        else if (!live.current.homeForeign) live.current.stepHistory(id);
        return;
      }
      const onPhotos = live.current.mode === "edit" && !exportOpenRef.current && !typing && !live.current.home;
      if (id === "select-all") {
        if (onPhotos) setSelection(new Set(live.current.photos.map((p) => p.path)));
        else document.execCommand("selectAll");
        return;
      }
      // Text picked on the page (not in a box) still copies as text.
      const textPicked = !typing && (window.getSelection()?.toString() ?? "") !== "";
      if (onPhotos && !live.current.noCopyPaste && !(id === "copy" && textPicked)) {
        if (id === "copy") setCopyMenuAsk((n) => n + 1);
        else live.current.pasteSettings("selected");
        return;
      }
      void invoke("mac_text_action", { action: id });
    }
    window.addEventListener("keydown", onKeyHandled);
    const unlisten = listen<string>("app-menu", (e) => onMenu(e.payload));
    return () => {
      window.removeEventListener("keydown", onKeyHandled);
      void unlisten.then((f) => f());
    };
  }, []);

  // A click on a photo in the filmstrip or library: Ctrl toggles it in the
  // selection (the open photo counts as selected until then), Shift takes the
  // range from the last one clicked; a plain click opens it and clears the selection.
  const pickPhoto = useCallback(
    (i: number, keys?: { ctrl: boolean; shift: boolean }) => {
      const path = photos[i]?.path;
      if (!path) return;
      // Shift: the range from the last photo clicked, or, with none clicked yet (the photo was resumed
      // or stepped to with the keys), from the photo on screen.
      const anchor = selectionAnchor.current ?? currentPath;
      if (keys?.shift && anchor) {
        const from = photos.findIndex((p) => p.path === anchor);
        const [lo, hi] = [Math.min(from < 0 ? i : from, i), Math.max(from < 0 ? i : from, i)];
        setSelection(new Set(photos.slice(lo, hi + 1).map((p) => p.path)));
      } else if (keys?.ctrl) {
        setSelection((prev) => {
          const next = new Set(prev.size > 0 ? prev : currentPath ? [currentPath] : []);
          if (!next.delete(path)) next.add(path);
          return next;
        });
        selectionAnchor.current = path;
      } else {
        setSelection(new Set());
        selectionAnchor.current = path;
        setCurrentPath(path);
        setStretchSource(null);
        setStretchChoices((c) => (c.haPath ? { ...c, haPath: null } : c));
      }
    },
    [photos, currentPath],
  );

  // Export. The edit of a photo not opened this session is read first, then
  // the engine settings are built from it exactly as the viewer's are, except
  // that Temperature and Tint are sent only when the photo's edit sets them
  // (otherwise the engine uses the photo's own as-shot values).
  const photoOf = useCallback((path: string) => photosByPath[path], [photosByPath]);
  const exportLoad = useCallback((path: string) => ensureEditLoaded(path, true), [ensureEditLoaded]);
  const settingsForExport = useCallback(
    (path: string): RenderSettings => {
      const s = snapshotOf(path);
      const values = { ...defaultsFor(path), ...s.edits } as Adjustments;
      const settings = engineSettingsFrom(
        values,
        false,
        s.profile ?? startProfileRef.current,
        s.mixer ?? DEFAULT_MIXER,
        s.curves ?? DEFAULT_CURVES,
        s.grade ?? DEFAULT_GRADE,
        s.crop ?? NO_CROP,
        s.removals ?? NO_REMOVALS,
        s.gradients ?? NO_GRADIENTS,
        s.creative ?? DEFAULT_CREATIVE,
      );
      if (s.edits?.temperature != null) settings.temperature = s.edits.temperature;
      if (s.edits?.tint != null) settings.tint = s.edits.tint;
      return settings;
    },
    [snapshotOf],
  );
  // The same file for a photo that isn't the current one, without making it the
  // current one (Retouch hands back photos it was only pasted onto, on leaving the
  // tab): its saved Edit settings are read, and it is graded with them.
  const prepareHandoff = useCallback(
    async (source: string) => {
      await ensureEditLoaded(source, true);
      const settings = settingsForExport(source);
      return renderHandoff(source, settings, JSON.stringify(settings));
    },
    [ensureEditLoaded, settingsForExport],
  );
  const exportFinished = useCallback((message: string) => setNotice(message), []);
  // Astro's layered TIFF: exported as Edit shows it, each layer with its own edit (none otherwise).
  const layersForExport = async (path: string): Promise<LayerRender[] | null> => {
    if (!shownOnlyInAstro(homeMode, "tifLayers") || !/\.tiff?$/i.test(path)) return null;
    const listed = path in tifLayersByPath ? tifLayersByPath[path] : await astroTifLayers(path).catch(() => null);
    return listed ? tifLayerRendersRef.current(path, settingsForExport(path), listed) : null;
  };
  const layersForExportRef = useRef(layersForExport);
  layersForExportRef.current = layersForExport;
  const layersForExportStable = useCallback((path: string) => layersForExportRef.current(path), []);
  // Export's order is the filmstrip's: a retouched TIFF goes where its photo does, not first.
  const exportTimeOf = useCallback(
    (path: string) => (photosByPath[path] ? stackTime(photosByPath[path], stackByMember, photosByPath) : 0),
    [photosByPath, stackByMember],
  );
  const exporter = useExport({
    photoOf,
    timeOf: exportTimeOf,
    ensureEdit: exportLoad,
    settingsFor: settingsForExport,
    layersFor: layersForExportStable,
    onFinished: exportFinished,
    startFolder: folder,
  });
  exportOpenRef.current = exporter.dialog !== null;

  // Timelapse's Render (Chris, 16 Dec): every frame, in order, rendered with its edit as Export renders it,
  // cut to the 16:9 video frame and put into a 1080p or 4K video (timelapse_render.rs). Several frames at
  // once, as Export does; the ramp is run first so every frame has its latest edit.
  const [tlRender, setTlRender] = useState<RenderState>({ kind: "idle" });
  const [hasFfmpeg, setHasFfmpeg] = useState(true);
  useEffect(() => {
    if (renderAsk) void flythroughFfmpeg().then(setHasFfmpeg).catch(() => setHasFfmpeg(false));
  }, [renderAsk]);
  const renderStop = useRef(false);
  const startRender = useCallback(async () => {
    const frames = tl.frames.map((f) => f.path);
    if (!folder || frames.length < 2) return;
    const video = tl.video;
    // A frame cut short (a bad copy) would stop the RAW decoder, and in an installed copy close the app.
    const short = await timelapseShortFrames(frames).catch(() => [] as string[]);
    if (short.length > 0) {
      setTlRender({ kind: "failed", message: shortFramesMessage(short) });
      return;
    }
    // Where to save it (Chris, 16 Dec, as the fly-through's): the working folder and the usual name to start with.
    const sep = folder.includes("\\") && !folder.includes("/") ? "\\" : "/";
    const folderName = folder.split(/[\\/]/).filter(Boolean).pop() ?? "timelapse";
    const saveTo = await saveDialog({
      title: "Save the timelapse video",
      defaultPath: `${folder.replace(/[\\/]+$/, "")}${sep}${folderName}_timelapse_${video.uhd ? "4k" : "1080p"}${video.portrait ? "_portrait" : ""}.mp4`,
      filters: [{ name: "MP4 video", extensions: ["mp4"] }],
    }).catch(() => null);
    if (!saveTo) return;
    renderStop.current = false;
    setTlRender({ kind: "rendering", done: 0, total: frames.length, cancelling: false });
    try {
      // Nothing is blended here (Chris, 16 Dec: only Prepare does that): the frames go as they are.
      await timelapseRenderStart(folder, frames.length, video.uhd, video.fps, video.colour, video.portrait, saveTo, video.quality);
      const workers = Math.max(1, await exportWorkers().catch(() => 1));
      let next = 0;
      const work = async () => {
        while (next < frames.length && !renderStop.current) {
          const i = next++;
          await exportLoad(frames[i]);
          const done = await timelapseRenderFrame(i, frames[i], settingsForExport(frames[i]), { x: video.x, y: video.y });
          setTlRender((s) => (s.kind === "rendering" ? { ...s, done: Math.max(s.done, done) } : s));
        }
      };
      await Promise.all(Array.from({ length: Math.min(workers, frames.length) }, work));
      if (renderStop.current) throw new Error("cancelled");
      const file = await timelapseRenderFinish();
      setTlRender({ kind: "done", file });
    } catch (e) {
      renderStop.current = true;
      await timelapseRenderCancel().catch(() => undefined);
      const message = e instanceof Error ? e.message : String(e);
      setTlRender(message === "cancelled" ? { kind: "idle" } : { kind: "failed", message });
    }
  }, [tl, folder, exportLoad, settingsForExport]);
  // Timelapse's Prepare (Chris, 16 Dec, hover "Interpolate"): the frames between the keyframes blended now,
  // then every frame's thumbnail and full picture brought up to date with its edit (Edit's own background
  // line, prepareFull: frames already up to date are skipped), with its progress on the timeline.
  const [prep, setPrep] = useState<{ done: number; total: number; finished: boolean; message?: string } | null>(null);
  const prepRun = useRef(0);
  const prepareFrames = useCallback(async () => {
    const run = ++prepRun.current;
    const frames = tl.frames.map((f) => f.path);
    if (frames.length === 0) return;
    const short = await timelapseShortFrames(frames).catch(() => [] as string[]);
    if (prepRun.current !== run) return;
    if (short.length > 0) {
      setPrep({ done: 0, total: frames.length, finished: true, message: shortFramesMessage(short) });
      await new Promise((r) => setTimeout(r, 8000));
      if (prepRun.current === run) setPrep(null);
      return;
    }
    setPrep({ done: 0, total: frames.length, finished: false, message: "Reading the frames' edits…" });
    const blended = await tl.settle();
    if (prepRun.current !== run) return;
    if (blended.keyframes < 2) {
      setPrep({ done: 0, total: frames.length, finished: true, message: `Prepare needs two or more keyframes (${blended.keyframes} now): edit a frame, press K or give it 5 stars` });
      await new Promise((r) => setTimeout(r, 4000));
      if (prepRun.current === run) setPrep(null);
      return;
    }
    setPrep({ done: 0, total: frames.length, finished: false, message: `Blended ${blended.changed} frame${blended.changed === 1 ? "" : "s"}; updating previews…` });
    prepareFull(frames);
    // Its progress: the frames no longer waiting in the line (the one rendering counts once it's done).
    const q = fullQueue.current;
    while (prepRun.current === run) {
      await new Promise((r) => setTimeout(r, 300));
      const waiting = frames.filter((p) => q.paths.has(p)).length;
      const done = q.running && waiting === 0 ? frames.length - 1 : frames.length - waiting - (q.running ? 1 : 0);
      if (!q.running && waiting === 0) break;
      setPrep((p) => ({ ...p, done: Math.max(0, done), total: frames.length, finished: false }));
    }
    if (prepRun.current !== run) return;
    setPrep({ done: frames.length, total: frames.length, finished: true, message: `Prepared: ${blended.changed} frame${blended.changed === 1 ? "" : "s"} blended, every preview up to date` });
    await new Promise((r) => setTimeout(r, 2500));
    if (prepRun.current === run) setPrep(null);
  }, [tl, prepareFull]);
  // Another folder or leaving timelapse: no progress left showing.
  useEffect(() => {
    prepRun.current++;
    setPrep(null);
  }, [folder, timelapse]);
  const cancelRender = useCallback(() => {
    renderStop.current = true;
    setTlRender((s) => (s.kind === "rendering" ? { ...s, cancelling: true } : s));
    void timelapseRenderCancel().catch(() => undefined);
  }, []);
  const closeRender = useCallback(() => {
    setRenderAsk(false);
    setTlRender({ kind: "idle" });
  }, []);
  const startExport = useCallback(() => {
    exporter.openFor({
      // The selected photos (Ctrl / Shift-click), else the open one; the dialog switches between this and all.
      selected: selection.size > 0 ? photos.filter((p) => selection.has(p.path)).map((p) => p.path) : currentPath ? [currentPath] : [],
      all: photos.map((p) => p.path),
    });
  }, [exporter.openFor, photos, selection, currentPath]);

  // Astro's 3D Fly-through (ASTRO_ADDS): the open layered TIFF's layers, each with its edit as Export
  // renders them, handed to the dialog, which makes the video from them.
  const [flyThrough, setFlyThrough] = useState<{ path: string; layers: LayerRender[] } | null>(null);
  // The button shows in astro Edit on any photo; on one that isn't Stretch's layered TIFF it says so in a
  // pop-up (Chris, 16 Dec).
  const [flyNeedsLayers, setFlyNeedsLayers] = useState(false);
  const openFlyThrough = useCallback(async () => {
    const path = currentPath;
    if (!path) {
      setFlyNeedsLayers(true);
      return;
    }
    await exportLoad(path).catch(() => {});
    const layers = await layersForExportRef.current(path).catch(() => null);
    if (layers) setFlyThrough({ path, layers });
    else setFlyNeedsLayers(true);
  }, [currentPath, exportLoad]);

  // Retouch hands its result back as a TIFF next to the RAW: `<name>_retouched.tif`,
  // then `_retouched-2`, `-3` ... so an earlier pass is never overwritten. A JPEG original
  // comes back as a JPEG (`.jpg`): TIFFs are too large for some users (Chris, 22 Nov).
  const handedBack = useRef(new Set<string>());
  const handBackPath = useCallback(
    (source: string) => {
      const slash = Math.max(source.lastIndexOf("/"), source.lastIndexOf("\\"));
      const dir = source.slice(0, slash + 1);
      const base = source.slice(slash + 1).replace(/\.[^.]+$/, "").replace(/_retouched(-\d+)?$/i, "");
      const ext = /\.jpe?g$/i.test(source) ? "jpg" : "tif";
      const taken = new Set([...Object.keys(photosByPath), ...handedBack.current].map((p) => p.replace(/\\/g, "/").toLowerCase()));
      for (let n = 1; ; n++) {
        const name = `${base}_retouched${n > 1 ? `-${n}` : ""}.${ext}`;
        if (!taken.has((dir + name).replace(/\\/g, "/").toLowerCase())) return dir + name;
      }
    },
    [photosByPath],
  );
  // The TIFF is written: it joins the library (stacked on top of its photo, with
  // the stars and pick the photo has), and Edit carries on with it if that photo
  // is still the one open - the TIFF starts neutral, the original keeps its settings.
  const currentPathRef = useRef(currentPath);
  currentPathRef.current = currentPath;
  const photoMapRef = useRef(photosByPath);
  photoMapRef.current = photosByPath;
  const onHandBack = useCallback(async (source: string, tif: string) => {
    handedBack.current.add(tif);
    const name = tif.split(/[\\/]/).pop();
    setHandBackStage(2);
    try {
      const added = await addPhoto(tif);
      const from = photoMapRef.current[source];
      const rating = from?.rating ?? added.rating;
      const pick = from?.pick ?? added.pick;
      if (from && (rating !== added.rating || pick !== added.pick)) await setRatingAndPick(tif, rating, pick).catch(() => undefined);
      setPhotosByPath((prev) => ({ ...prev, [added.path]: { ...added, rating, pick } }));
      if (currentPathRef.current === source) {
        setCurrentPath(added.path);
        setHandBackOpening(added.path);
        setHandBackStage(3);
      } else {
        // More photos still to come in this batch: the bar carries on to the next one.
        const more = batchRef.current !== null && batchRef.current.index < batchRef.current.total;
        setHandBackStage(more ? 1 : null);
      }
      const batch = batchRef.current;
      if (batch && batch.total > 1) {
        setNotice(batch.index >= batch.total ? `${batch.total} retouched photos saved and stacked on their originals.` : null);
      } else {
        setNotice(`Retouched photo saved as ${name}: edit it here, or open the original from its stack.`);
      }
      if (!batch || batch.index >= batch.total) {
        batchRef.current = null;
        setHandBackBatch(null);
      }
    } catch (e) {
      setHandBackStage(null);
      setNotice(`Retouched photo saved as ${name}, but it couldn't be added to the library: ${e}`);
    }
  }, []);
  // Leaving Retouch hands back every photo with edits, one after another: which of how many.
  // (index 0: they are being prepared, none started yet.)
  const batchRef = useRef<{ index: number; total: number } | null>(null);
  const [handBackBatch, setHandBackBatch] = useState<{ index: number; total: number } | null>(null);
  // The window is closing: a save still running, or one closing starts, says so.
  const closingRef = useRef(false);
  const CLOSING_NOTICE = "Saving Retouch's edits before closing…";
  const onHandBackBatch = useCallback((total: number) => {
    setNotice(closingRef.current ? CLOSING_NOTICE : null);
    batchRef.current = { index: 0, total };
    setHandBackBatch({ index: 0, total });
    setHandBackStage(1);
  }, []);
  const onHandBackStart = useCallback((_source: string, batch?: { index: number; total: number }) => {
    setNotice(closingRef.current ? CLOSING_NOTICE : null);
    batchRef.current = batch ?? null;
    setHandBackBatch(batch ?? null);
    setHandBackStage(1);
  }, []);
  // Which step of getting the retouched TIFF back is running (1 saving, 2 adding it
  // to the library, 3 opening it), for the progress bar: a big Fuji TIFF takes a few
  // seconds at each. It ends when the engine's picture of the TIFF is on screen.
  const [handBackStage, setHandBackStage] = useState<1 | 2 | 3 | null>(null);
  const [handBackOpening, setHandBackOpening] = useState<string | null>(null);
  useEffect(() => {
    if (handBackStage !== 3) return;
    // Done when the engine's picture of the TIFF is up; given up if the user moved to another photo.
    if ((engineReady && currentPath === handBackOpening) || currentPath !== handBackOpening) {
      setHandBackStage(null);
      setHandBackOpening(null);
    }
  }, [handBackStage, handBackOpening, engineReady, currentPath]);
  // Retouch's "hand back everything with edits now" (its work is only in memory until then).
  const retouchFlush = useRef<(() => Promise<void>) | null>(null);
  const handBack = useMemo(
    () => ({
      path: handBackPath,
      onHandBack,
      onStart: onHandBackStart,
      onBatch: onHandBackBatch,
      register: (flush: (() => Promise<void>) | null) => {
        retouchFlush.current = flush;
      },
    }),
    [handBackPath, onHandBack, onHandBackStart, onHandBackBatch],
  );

  // Closing the app: Retouch's photos with edits are handed back first (as leaving its
  // tab does), the last edits written to their .rpd, then the hand-off TIFFs of every
  // folder opened this session cleared (a cache, ~100 MB each), then the window goes.
  // Closing again while that runs closes straight away.
  // Moving the window to a monitor with another scale (1.6 to 1) left a white strip on the right
  // and bottom (Chris, 21 Nov, Linux): WebKitGTK keeps its old size for a moment and paints what it
  // hasn't drawn white. The web view's own background is set dark (that strip, if any, is then
  // invisible), and a scale change re-lays the page out.
  useEffect(() => {
    void getCurrentWebview()
      .setBackgroundColor("#080808")
      .catch(() => undefined);
    let un: (() => void) | undefined;
    void getCurrentWindow()
      .onScaleChanged(() => {
        window.dispatchEvent(new Event("resize"));
        requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
      })
      .then((u) => (un = u))
      .catch(() => undefined);
    return () => un?.();
  }, []);
  const foldersSeen = useRef(new Set<string>());
  useEffect(() => {
    if (folder) foldersSeen.current.add(folder);
  }, [folder]);
  useEffect(() => {
    const win = getCurrentWindow();
    const unlisten = win.onCloseRequested(async (event) => {
      event.preventDefault();
      if (closingRef.current) {
        void closeApp().catch(() => win.destroy());
        return;
      }
      closingRef.current = true;
      try {
        // Going back to Edit has normally saved them all already, and then this does nothing and says
        // nothing. The message comes with a photo that is really being saved (onHandBackBatch,
        // onHandBackStart), or now if a save from leaving Retouch is still running.
        if (retouchFlush.current) {
          if (batchRef.current) setNotice(CLOSING_NOTICE);
          await retouchFlush.current();
        }
      } catch {
        // Closing anyway: whatever was handed back is saved.
      }
      // The .rpd writer saves 0.4 s after a change.
      await new Promise((resolve) => setTimeout(resolve, 600));
      await clearHandoffs([...foldersSeen.current]).catch(() => 0);
      // (Linux: WebKit's web process stopped first, so it can't crash on the way out; quit.rs.)
      void closeApp().catch(() => win.destroy());
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);

  // All | Rated | Unrated (once the shoot is organised), for both filmstrips.
  const viewSwitch = folderViewsState && (
    <ViewSwitch
      view={viewOf(folder, folderViewsState)}
      views={folderViewsState}
      onView={(v) => void loadFolder(folderFor(v, folderViewsState), true)}
    />
  );

  // The filmstrip (right-hand bar).
  const filmstrip = (
    <Filmstrip
      photos={photos}
      total={allPhotos.length}
      counts={stripCounts}
      filter={stripFilter}
      onFilter={setStripFilter}
      currentIndex={currentIndex}
      onSelect={pickPhoto}
      selection={selection}
      stacks={stackBadges}
      onToggleStack={toggleStack}
      ready={ready}
      transforms={autoTransforms}
      denoised={denoisedPaths}
      looks={shownLooks}
      edited={editedPaths}
      keyframes={timelapse ? tl.keyframes : undefined}
      viewSwitch={viewSwitch}
      onMenu={openLibraryMenu}
    />
  );

  return (
    <HomeModeContext.Provider value={homeModeState}>
    <div className={`app-shell${astro ? " astro" : ""}${timelapse ? " timelapse" : ""}`}>
      <TitleBar
        progress={progress}
        onCancelRead={cancelFolderRead}
        mode={atHome ? undefined : mode}
        statusSlot={mode === "retouch" && !atHome ? setRetouchStatus : undefined}
        // A retouched photo coming back into Edit: in the title bar's loading bar, as everything else.
        handBack={
          handBackStage === null
            ? null
            : handBackBatch && handBackBatch.total > 1
              ? {
                  label:
                    handBackBatch.index === 0
                      ? `Rendering ${handBackBatch.total} retouched photos`
                      : `Retouched ${handBackBatch.index} of ${handBackBatch.total}: ${handBackStage === 1 ? "saving the TIFF" : handBackStage === 2 ? "adding it to the library" : "opening it"}`,
                  fraction: (Math.max(handBackBatch.index, 1) - 1 + handBackStage / 3) / handBackBatch.total,
                }
              : {
                  label: handBackStage === 1 ? "Saving the retouched TIFF" : handBackStage === 2 ? "Adding it to the library" : "Opening the retouched photo",
                  fraction: handBackStage / 3,
                }
        }
      />
      {menu && <ContextMenu x={menu.x} y={menu.y} items={menu.items} ask={menu.ask} header={menu.header} onClose={closeMenu} />}
      {!atHome && (
      <TopBar
        folder={folder}
        profile={profile}
        profileEnabled={Boolean(currentPhoto)}
        finishedPicture={isFinishedPicture(currentPath)}
        profileOnFinished={
          // Astro picks one for a finished picture; elsewhere only to show, or take off, one picked there.
          shownOnlyInAstro(homeMode, "finishedProfile") || profileIsOnFinished ? (profileIsOnFinished ? profile : "asIs") : undefined
        }
        adobeAvailable={adobeAvailable}
        userProfiles={userProfilesList}
        onAddProfiles={() => void addOwnProfiles()}
        camera={preview?.path === currentPath ? preview?.camera : undefined}
        onOpenFolder={openFolder}
        onHome={() => setHome(true)}
        mode={mode}
        onMode={pickModeChecked}
        onOpenFile={() => void openStretchFile()}
        onMerge={() => setMergeAsk({ rows: [], single: null })}
        turn={{
          onTurn: (by) => setStretchChoices((c) => ({ ...c, quarter: turnOf((c.quarter ?? 0) + by) })),
          disabled: !stretchPath || !currentPhoto || stretchRendering,
        }}
        modes={astro ? ASTRO_MODES : MODES}
        atHome={atHome}
        retouchSlots={{ left: setRetouchLeft, right: setRetouchRight }}
        cropping={cropping}
        onCrop={() => {
          if (!currentPhoto || home) return;
          // As the R key: Crop closes Remove and the masks (Patch and the Bokeh brush close themselves).
          setRemoving(false);
          setGradientTool(false);
          setCropping((c) => !c);
        }}
        removing={removing}
        removeOff={removeOff}
        onRemove={() => currentPhoto && !home && void toggleRemoving()}
        patching={patchTool}
        onPatch={() => {
          if (!currentPhoto || home) return;
          setCropping(false);
          setRemoving(false);
          setGradientTool(false);
          setPatchTool((t) => !t);
        }}
        gradientTool={gradientTool}
        onGradient={() => {
          if (!currentPhoto || home) return;
          setCropping(false);
          setRemoving(false);
          setGradientTool((t) => !t);
        }}
        tifLayers={
          tifLayers
            ? {
                open: tifPanel,
                onToggle: () => setTifPanel((o) => !o),
              }
            : undefined
        }
        flyThrough={
          shownOnlyInAstro(homeMode, "flyThrough")
            ? { onOpen: () => void openFlyThrough(), disabled: home || Boolean(flyThrough) || flyNeedsLayers }
            : undefined
        }
        homeEnabled={Boolean(currentPhoto) && !home}
        homeAlways={astroEmptyEdit}
        hidePlugins={hidden("plugins")}
        hideRemove={hidden("remove")}
        library={libraryView}
        onLibrary={(on) => {
          if (on) {
            setCropping(false);
            setRemoving(false);
            setGradientTool(false);
          }
          setLibraryView(on);
        }}
        selectedCount={selection.size}
        exportEnabled={photos.length > 0 && !home && !exporter.dialog?.running}
        onExport={timelapse ? () => setRenderAsk(true) : startExport}
        render={timelapse}
        prepare={timelapse ? { onPrepare: () => void prepareFrames(), disabled: photos.length === 0 || home, busy: prep !== null && !prep.finished } : undefined}
        centre={timelapse ? <TimelapseSwitch /> : undefined}
        onProfileChange={setProfile}
        lensMenu={
          hidden("lens") ? null : (
          <LensMenu
            path={currentPath && !home ? currentPath : null}
            auto={lensAuto}
            on={(values.lensCorrect ?? (lensAuto ? 100 : 0)) > 0}
            rev={lensRev}
            onAuto={setLensAuto}
            onPhoto={setLensPhoto}
            onChoose={(exif, id) => void chooseLens(exif, id)}
            onLoadProfiles={() => void loadLensProfiles()}
            values={values}
            onSet={setPhotoValues}
            picking={picker === "fringe"}
            onPickFringe={() => togglePicker("fringe")}
          />
          )
        }
        autoStyleMenu={
          <>
            {!hidden("teach") && (
            <AutoStyleMenu
              styles={autoStyles}
              applyDisabled={!folder}
              works={!hidden("peopleMask")}
              worksBusy={subjectProgress != null}
              progress={autoStyleProgress}
              fraction={autoStyleFraction}
              onApply={(s, scope) => void applyAutoStyle(s, scope)}
              onTrain={(name, folders) => void trainStyle(name, folders)}
              onIncrease={(s, folders) => void trainStyle(s.name, folders, s)}
              onImport={(files) => void importStyles(files)}
              onExport={(s, folderChosen) => void exportStyle(s, folderChosen)}
              onExportAll={(folderChosen) => void exportAllStyles(folderChosen)}
            />
            )}
            {!hidden("peopleMask") && <SubjectAllButton disabled={!folder || photos.length === 0} progress={subjectProgress} fraction={subjectFraction} count={photos.length} onApply={() => void applySubjectAll()} onCancel={cancelSubjectAll} />}
            {!hidden("batchDenoise") && <DenoiseMenu disabled={!folder || photos.length === 0} progress={denoiseProgress} onApply={(iso, amount) => void applyDenoiseAll(iso, amount)} />}
            {!hidden("copyPaste") && (
            <CopyPasteMenu
              disabled={!currentPhoto || home}
              groups={copyGroups}
              onGroupsChange={changeCopyGroups}
              copied={copied ? `${baseName(copied.from)}, ${copied.groups.length} group${copied.groups.length === 1 ? "" : "s"}` : null}
              onCopy={copySettings}
              onPaste={pasteSettings}
              pasteFresh={Boolean(copied && !copied.pasted)}
              selectedCount={selection.size}
              openAsk={copyMenuAsk}
            />
            )}
          </>
        }
        presetMenu={
          hidden("presets") ? null : (
          <PresetMenu
            presets={presets}
            disabled={!folder}
            onApply={applyPreset}
            onSave={savePresetFromPhoto}
            onDelete={removePreset}
            onImport={() => void importLightroomPresets()}
            onExport={() => void exportAllPresets()}
          />
          )
        }
      />
      )}
      {undoDelete && (
        <div className="notice-banner">
          <span>{undoDelete.text}</span>
          <button type="button" className="notice-banner__action" onClick={() => void undoTrash(undoDelete.items)} title={keyLabel("Put them back (Ctrl+Z)")}>
            Undo
          </button>
          <button type="button" onClick={() => setUndoDelete(null)} title="Dismiss">
            ×
          </button>
        </div>
      )}
      {gpuLow && (
        <div className="notice-banner">
          <span>
            GPU (Smarter) needs about {(gpuLow.needMb / 1024).toFixed(1)} GB of graphics memory, but only {(gpuLow.freeMb / 1024).toFixed(1)} GB of the card&apos;s{" "}
            {(gpuLow.totalMb / 1024).toFixed(0)} GB is free (the rest is in use by RapidOne&apos;s screen and other programs). Close some programs, or remove on the CPU.
          </span>
          <button
            type="button"
            className="notice-banner__action"
            title="Remove this on the CPU instead (Remove switches to CPU)"
            onClick={() => {
              const g = gpuLow;
              setGpuLow(null);
              void setRemovalMode("lite")
                .then(refreshRemover)
                .then(() => runRemove(g.path, g.run, g.seed, g.replace));
            }}
          >
            Use CPU
          </button>
          <button
            type="button"
            className="notice-banner__action"
            style={{ marginLeft: 8 }}
            title="Try on the graphics card anyway. If it runs out of memory, GPU (Smarter) won't work again until RapidOne restarts"
            onClick={() => {
              const g = gpuLow;
              setGpuLow(null);
              void gpuRemoveTryAnyway().then(() => runRemove(g.path, g.run, g.seed, g.replace));
            }}
          >
            Try anyway
          </button>
          <button type="button" onClick={() => setGpuLow(null)} title="Dismiss">
            ×
          </button>
        </div>
      )}
      {pickNote && <div className="pick-toast">{pickNote}</div>}
      {notice && (
        <div className="notice-banner">
          <span>{notice}</span>
          <button type="button" onClick={() => setNotice(null)} title="Dismiss">
            ×
          </button>
        </div>
      )}
      {pasteProgress && (
        <>
          {/* A paste's subjects / depth being found: editing carries on meanwhile (Chris, 4 Dec). */}
          <div className="handback-progress" role="status">
            <span className="handback-progress__label">
              {`${
                pasteProgress.subjects && pasteProgress.depths
                  ? "Pasted photos: finding subjects and depth"
                  : pasteProgress.subjects
                    ? "Pasted photos: finding subjects"
                    : "Pasted photos: finding depth"
              }: ${pasteProgress.done} of ${pasteProgress.total}`}
            </span>
            <div className="handback-progress__bar">
              <div className="handback-progress__fill" style={{ width: `${Math.max(3, (pasteProgress.done / Math.max(1, pasteProgress.total)) * 100)}%` }} />
            </div>
            <button
              type="button"
              className="handback-progress__stop"
              onClick={stopRefreshing}
              title="Stop after this photo: the settings stay pasted; the rest are brought up to date when they're opened"
            >
              Stop
            </button>
          </div>
        </>
      )}
      {upscaleJob && (
        // Upscale's queue: editing carries on meanwhile.
        <div className="handback-progress" role="status">
          <span className="handback-progress__label">
            {`Upscaling${upscaleJob.total > 1 ? ` ${Math.max(1, upscaleJob.index)} of ${upscaleJob.total}` : ""}${upscaleJob.name ? ` (${upscaleJob.name})` : ""}: ${upscaleJob.what}`}
          </span>
          <div className="handback-progress__bar">
            <div className="handback-progress__fill" style={{ width: `${Math.max(3, upscaleJob.progress * 100)}%` }} />
          </div>
          <button type="button" className="handback-progress__stop" onClick={stopUpscale} title="Stop: the photo being upscaled isn't saved; those already done stay">
            Stop
          </button>
        </div>
      )}
      {error && (
        <div className="error-banner">
          <span>{error}</span>
          <button type="button" onClick={() => setError(null)} title="Dismiss">
            ×
          </button>
        </div>
      )}
      {timelapse && mode === "edit" && !homeLayout && (
        // Timelapse's timeline, across the top under the bar (Chris, 15 Dec).
        <TimelapseTimeline
          frames={tl.frames}
          current={Math.max(0, tl.frames.findIndex((f) => f.path === currentPath))}
          keyframes={tl.keyframes}
          brightness={tl.brightness}
          target={tl.target}
          lines={timelineLines}
          onSeek={(i) => {
            const f = tl.frames[i];
            if (f) setCurrentPath(f.path);
          }}
          onToggleKey={(i) => {
            const f = tl.frames[i];
            if (f) tl.toggleKeyframe(f.path);
          }}
          progress={prep && !prep.finished ? { done: prep.done, total: prep.done > 0 ? prep.total : 0 } : null}
          note={
            prep
              ? prep.finished || prep.done === 0
                ? (prep.message ?? "")
                : `Updating previews ${prep.done} / ${prep.total}`
              : tl.measuring
              ? `Measuring brightness ${tl.measuring.done} / ${tl.measuring.total}`
              : tl.blend?.phase === "blending"
                ? "Blending the frames between the keyframes…"
                : tl.blend?.phase === "done"
                  ? tl.blend.frames > 0
                    ? `Blended: ${tl.blend.frames} frame${tl.blend.frames === 1 ? "" : "s"} updated`
                    : "Blended: every frame already up to date"
                  : tl.keyframes.size < 2
                    ? `${tl.keyframes.size === 1 ? "1 keyframe: " : ""}Edit a frame, press K or give it 5 stars to make keyframes: two or more, then Prepare`
                    : tl.stale
                      ? "Keyframes changed: press Prepare to blend the frames between them"
                      : null
          }
        />
      )}
      {editLayout && (
      <div className="workspace">
        <div className="workspace__main">
          {findingSubject && findingSubject === currentPath && (
            <div className="subject-finding" role="status">
              <Loader2 size={13} className="spin" /> Finding subject…
            </div>
          )}
          {findingDepth && findingDepth === currentPath && !(findingSubject === currentPath) && (
            <div className="subject-finding" role="status">
              <Loader2 size={13} className="spin" /> Finding depth…
            </div>
          )}
          {libraryView && !atHome && (
            <Library
              bottomInset={panelVisible && currentPhoto ? dockHeight : 0}
              photos={photos}
              ready={ready}
              transforms={autoTransforms}
              denoised={denoisedPaths}
              looks={shownLooks}
              edited={editedPaths}
              total={allPhotos.length}
              counts={stripCounts}
              filter={stripFilter}
              onFilter={setStripFilter}
              viewSwitch={viewSwitch}
              currentPath={currentPath}
              selection={selection}
              stacks={stackBadges}
              onToggleStack={toggleStack}
              onSelect={pickPhoto}
              onOpen={(i) => {
                setSelection(new Set());
                setCurrentPath(photos[i].path);
                setStretchSource(null);
                setStretchChoices((c) => (c.haPath ? { ...c, haPath: null } : c));
                setLibraryView(false);
              }}
              onSelectAll={() => setSelection(new Set(photos.map((p) => p.path)))}
              onSelectNone={() => setSelection(new Set())}
              onMenu={openLibraryMenu}
              size={libraryZoom}
              onSize={setLibraryZoom}
            />
          )}
          <Viewer
            photo={homeForeign ? null : (handover?.photo ?? currentPhoto)}
            onSwipe={goToPhoto}
            grid={keystoneGrid}
            preview={handover?.preview ?? viewerPreview}
            cameraPreview={cameraPreview}
            // Stretch (Chris, 7 Dec: no View panel): Before is the stack as it is, linear, After the stretch.
            beforePreview={mode === "stretch" ? (stretchBefore && currentPath ? { path: currentPath, imageBase64: stretchBefore } : null) : beforePreview}
            compareWith={mode === "stretch" ? "before" : compareWith}
            onCompareWith={mode === "stretch" ? undefined : setCompareWith}
            noCompare={libraryView}
            pickOverlay={
              picker && mode === "edit" && !libraryView
                ? (image) => <PickOverlay kind={picker} image={image} onPick={(x, y) => void pickAt(picker, x, y)} onCancel={() => setPicker(null)} />
                : // Timelapse's Render open: the 16:9 video frame on the picture, dragged to place it.
                  timelapse && renderAsk && mode === "edit" && !libraryView
                  ? (image) => <VideoFrameOverlay image={image} video={tl.video} onVideo={tl.setVideo} locked={tlRender.kind === "rendering"} />
                  : undefined
            }
            pictureOverlay={
              panelMode === "creative"
                ? creativeShowDepth && creativeDepthImage
                  ? { src: creativeDepthImage }
                  : creativeTint && creativeTintImage
                    ? { src: creativeTintImage }
                    : null
                : null
            }
            onCompareStart={() => mode === "edit" && compareWith === "before" && requestBefore(currentPath)}
            keysActive={(mode === "edit" || mode === "stretch") && !atHome && !cropping && menu === null}
            values={values}
            curves={curves}
            grade={grade}
            index={currentIndex}
            total={photos.length}
            onOpenFolder={openFolder}
            home={home || (homeMode === "astro" && !modePicked)}
            emptyEdit={astroEmptyEdit || (mode === "stretch" && (!currentPhoto || !stretchPath))}
            emptyTitle={mode === "stretch" ? "STRETCH // bring out the faint" : undefined}
            // Stretch works on one Working file (Chris, 1 Dec), so its empty screen opens the file picker (Chris, 16 Dec).
            emptyOpen={mode === "stretch" ? { text: "> open working file", run: () => void openStretchFile() } : undefined}
            folderName={folder && !homeForeign ? (folder.split(/[\\/]/).filter(Boolean).pop() ?? folder) : null}
            onResume={() => {
              setHome(false);
              setModePicked(true);
            }}
            resumeSession={resumeSession}
            progress={progress}
            startImage={startImage ?? HOME_BACKDROP[timelapse ? "timelapse" : "photography"]}
            // Astro's home tunnel (and its empty Edit / Stretch): astro's own last Edit picture, Storr if none yet.
            tunnelImage={astro ? { src: astroTunnel?.src ?? HOME_BACKDROP.astro } : undefined}
            still={held !== null || adjusting || (mode === "stretch" && stretchHeld)}
            // With the masks open, right-click does nothing (no photo menu over the layers).
            onMenu={gradientTool ? () => undefined : mode === "stretch" ? openStretchMenu : openLoupeMenu}
            fullFrame={fullFrame}
            bottomInset={panelVisible && !home && !homeLayout && (shownPhoto || mode === "stretch") ? dockHeight : 0}
            surround={surround}
            resizeAtOnce={astro}
            cropping={cropping}
            crop={crop}
            cropAspect={cropAspect}
            onCrop={setCrop}
            onCropAspect={setCropAspect}
            onCropDone={() => setCropping(false)}
            removing={removing || gradientTool || patchTool || bokehBrush}
            overlayZooms={gradientTool || patchTool || bokehBrush}
            onDetailActive={onDetailActive}
            detailKey={
              mode === "stretch" && stretchPreviewOn
                ? `${currentPath}\u0001stretch\u0001${JSON.stringify(stretchParams(stretch, { ...stretchChoicesHere, quarter: shownTurn }, stretchPreset, haFound, nbSet, linesFound, dualBandHere, stretchPath, shoFileHere, seestarHere))}`
                : `${currentPath}\u0001${engineKey}\u0001${creativeFull}`
            }
            onDetail={(rect, w, h, interactive) =>
              !currentPath
                ? Promise.reject()
                : tifLayers && mode === "edit"
                  ? // Astro's layered TIFF zoomed in: each layer's part at full resolution with its own edit, put together.
                    renderLayersDetail(currentPath, tifLayerRendersRef.current(currentPath, engineSettingsRef.current) ?? [], rect, w, h, interactive)
                : mode === "stretch" && stretchPreviewOn
                  ? // Stretch zoomed in: the part on screen at full resolution, as the final render has it (Chris, 1 Dec).
                    astroStretchDetail(stretchPath ?? currentPath, stretchParams(stretch, { ...stretchChoicesHere, quarter: shownTurn }, stretchPreset, haFound, nbSet, linesFound, dualBandHere, stretchPath, shoFileHere, seestarHere), rect, w, h)
                  : renderDetail(currentPath, engineSettingsRef.current, rect, w, h, interactive)
            }
            removeOverlay={(img, frame) => bokehBrush ? (
              <BokehBrushOverlay
                image={img}
                frame={frame}
                keepStrokes={creative.bokeh.keepStrokes}
                blurStrokes={creative.bokeh.blurStrokes}
                onStroke={(m, stroke) => {
                  const b = creative.bokeh;
                  // Erase takes paint out of both (each list's own erase strokes, in order).
                  setBokeh(
                    m === "keep"
                      ? { keepStrokes: [...b.keepStrokes, stroke] }
                      : m === "blur"
                        ? { blurStrokes: [...b.blurStrokes, stroke] }
                        : { keepStrokes: b.keepStrokes.length ? [...b.keepStrokes, stroke] : [], blurStrokes: b.blurStrokes.length ? [...b.blurStrokes, stroke] : [] },
                    null,
                  );
                }}
                onClear={() => setBokeh({ keepStrokes: [], blurStrokes: [] }, null)}
                onFeather={(feather) => {
                  // Feather softens what's painted already, live (Chris, 29 Nov); one undo step per drag.
                  const b = creative.bokeh;
                  const soften = (list: typeof b.keepStrokes) => list.map((st) => (st.erase ? st : { ...st, feather }));
                  if (b.keepStrokes.length || b.blurStrokes.length) setBokeh({ keepStrokes: soften(b.keepStrokes), blurStrokes: soften(b.blurStrokes) }, "creative:bokehBrushFeather");
                }}
                blurDepth={creative.bokeh.blurDepth ?? 0}
                onBlurDepth={(blurDepth) => setBokeh({ blurDepth }, "creative:bokehBlurDepth")}
                onDone={() => setBokehBrush(false)}
              />
            ) : patchTool ? (
              <PatchOverlay
                image={img}
                frame={frame}
                patches={patchList}
                mode={patchMode}
                onMode={setPatchMode}
                onAdd={(patch) => changeSpots((list) => [...list, patch])}
                onChange={(index, patch, key) => changeSpots((list) => list.map((s, i) => (i === index ? patch : s)), key ?? null)}
                onDelete={(index) => changeSpots((list) => list.filter((_, i) => i !== index))}
                onDone={() => setPatchTool(false)}
              />
            ) : gradientTool ? (
              <GradientOverlay
                image={img}
                frame={frame}
                path={currentPath ?? undefined}
                gradients={gradients}
                onChange={(list, key) => {
                  if (!currentPath) return;
                  record(currentPath, key);
                  if (list.length > gradients.length) setMaskShow(true);
                  setGradientsByPath((prev) => withEntry(prev, currentPath, list.length ? list : undefined));
                }}
                maskOverlay={maskOverlayFor}
                depthOverlay={depthOverlayFor}
                depthAt={depthAtFor}
                rangeAt={rangeAtFor}
                objectMask={objectMaskFor}
                partsMask={partsMaskFor}
                peopleOn={peopleOnFor}
                peopleSubject={peopleSubjectFor}
                sceneInfo={sceneInfoFor}
                onPicked={setMaskPicked}
                showMask={maskShow}
                onShowMask={() => setMaskShow((v) => !v)}
                maskPin={maskPinFor}
                onClose={() => setGradientTool(false)}
              />
            ) : (
              <RemoveOverlay
                key={removeWhole}
                startWhole={removeWhole > 0}
                image={img}
                frame={frame}
                busy={removeBusy}
                count={removals.filter((r) => !isPatch(r)).length}
                canFind={canFind}
                modes={removeModes}
                onMode={chooseRemover}
                onFind={findInPhoto}
                onRemoveAll={(found, what) => void removeAllFound(found, what)}
                onRemovePainted={(painted, what) => void removePaintedShape(painted, what)}
                onRemove={(area, what, outline) => void removeArea(area, what, outline)}
                onClearAll={clearRemovals}
                removed={removals.flatMap((r) => (isPatch(r) ? [] : [{ file: r.file, area: r.area }]))}
                onUndoOne={undoRemoval}
                onRetry={canRetry ? retryRemove : undefined}
                onDone={() => {
                  setRemoving(false);
                  setRemoveWhole(0);
                }}
              />
            )}
          />
          {/* Astro's TIF layers (astroMode.tsx ASTRO_ADDS): the layer list over the photo, like the masks'. */}
          {tifPanel && tifLayers && currentPath && tifSelected && mode === "edit" && !libraryView && (
            <TifLayersPanel
              layers={[...tifLayers, { name: TIF_BOTH, blend: "adjust" }]}
              selected={tifSelected}
              hidden={tifLayerHidden[currentPath] ?? []}
              onSelect={selectTifLayer}
              onToggle={(name) => {
                const path = currentPath;
                setTifLayerHidden((prev) => {
                  const off = prev[path] ?? [];
                  return { ...prev, [path]: off.includes(name) ? off.filter((n) => n !== name) : [...off, name] };
                });
              }}
            />
          )}
          {/* The Depth Scope popped out over the photo (Creative): its own chunk (lazy). */}
          {creativeShown && !creativeScopeDocked && currentPath && (
            <Suspense fallback={null}>
              <DepthScope
                key={scopeKey}
                path={currentPath}
                lights={lightScope(creative.relight, selectedLight)}
                planes={{
                  ...creativeBand,
                  focus: creativeFocus?.control ?? undefined,
                  fog: creative.mist.enabled ? creative.mist.start / 100 : undefined,
                  fogFar: creative.mist.enabled && creative.mist.far > 0 ? creative.mist.far / 100 : undefined,
                  fogHeight: Math.max(0, Math.min(1, creative.mist.height / 100)),
                  fadeNear: 0,
                  fadeFar: 0,
                }}
                onPlanesChange={(p, key) => {
                  if (p.fog !== undefined && Math.abs(p.fog * 100 - creative.mist.start) > 0.01) setMist({ start: Math.max(creative.mist.far, p.fog * 100) }, key);
                  else if (p.focus !== undefined && creativeFocus && Math.abs(p.focus - creativeFocus.control) > 1e-4) pickFocusAtDepth(p.focus);
                  else setCreativePlanes(p, key);
                }}
                onPick={(control) => pickFocusAtDepth(control)}
                onRedock={() => setCreativeScopeDocked(true)}
              />
            </Suspense>
          )}
          {/* The Relight space undocked over the photo, as the Depth Scope is. */}
          {creativeShown && !relightScopeDocked && currentPath && (
            <Suspense fallback={null}>
              <RelightScope
                key={`relight-${scopeKey}`}
                path={currentPath}
                lights={creative.relight.lights}
                selected={selectedLight}
                onSelect={setSelectedLight}
                onMove={(id, patch) => setLight(id, patch, `relight:${id}:place`)}
                onEdit={setLight}
                onAdd={(typeId, place) => addLightTo("point", typeId, place)}
                onRemove={removeLightFrom}
                ambient={creative.relight.ambient}
                photoKelvin={values.temperature}
                onAmbient={(v, key) => setRelight({ ambient: v }, key)}
                docked={false}
                onRedock={() => setRelightScopeDocked(true)}
              />
            </Suspense>
          )}
        </div>
        {/* The filmstrip ends above the docked panel, which runs the workspace's full width under it.
            Not on astro's empty Edit (the tunnel with "> open working folder"): it's a home screen, no strip there (Chris, 16 Dec). */}
        {!homeLayout && !libraryView && (
          <div className="filmstrip-wrap" style={{ paddingBottom: panelVisible && (shownPhoto || mode === "stretch") ? dockHeight : 0 }}>
            {filmstrip}
          </div>
        )}
          {mergeAsk && mode === "stretch" && (
            <MergeDialog
              initial={mergeAsk.rows}
              alignAlways={mergeAsk.align}
              onMerge={(r) => void mergeStacks(r)}
              onClose={() => {
                const single = mergeAsk.single;
                setMergeAsk(null);
                if (single) void openStretchOn(single);
                else backHomeIfEmpty();
              }}
            />
          )}
          {includeAsk && mode === "stretch" && (
            <div className="starnet-dialog" role="dialog" aria-modal="true" aria-label={`Combine ${includeAsk.others.length + 1} stacks?`} onKeyDown={(e) => e.stopPropagation()}>
              <div className="starnet-dialog__box terminal">
                {/* Chris, 15 Dec: "shouldn't it say Combine (no) stacks?": the count is the opened stack and the others. */}
                <div className="terminal__line terminal__line--title">{`COMBINE ${includeAsk.others.length + 1} STACKS?`}</div>
                <p>
                  <b>{includeAsk.path.split(/[\\/]/).pop()}</b> has {includeAsk.others.length === 1 ? "another stack" : `${includeAsk.others.length} other stacks`} beside it:{" "}
                  {includeAsk.others.map((o) => o.path.split(/[\\/]/).pop()).join(", ")}. Combine then shows each one with its type, to check before merging.
                </p>
                <div className="starnet-dialog__actions">
                  <button
                    type="button"
                    className="terminal__prompt"
                    autoFocus
                    onClick={() => {
                      const ask = includeAsk;
                      setIncludeAsk(null);
                      void includeStacks(ask);
                    }}
                  >
                    {"> combine them"}
                  </button>
                  <button
                    type="button"
                    className="terminal__alt"
                    onClick={() => {
                      const single = includeAsk.single;
                      setIncludeAsk(null);
                      if (single) void openStretchOn(single);
                    }}
                  >
                    {"> just this one"}
                  </button>
                </div>
              </div>
            </div>
          )}
          {tiffAsk && mode === "stretch" && (
            <div className="starnet-dialog" role="dialog" aria-modal="true" aria-label="What is this TIFF?" onKeyDown={(e) => e.stopPropagation()}>
              <div className="starnet-dialog__box terminal">
                <div className="terminal__line terminal__line--title">WORKING FILE // what is it?</div>
                <p>
                  <b>{tiffAsk.split(/[\\/]/).pop()}</b> is a TIFF, which doesn't say how it was shot. It has to be linear (not stretched yet).
                </p>
                <div className="starnet-dialog__actions">
                  {(
                    [
                      ["broadband", "> broadband", "Colour as shot (a UV/IR-cut or no filter)"],
                      ["ho", "> HO", "A dual-band (Ha + OIII) stack: Ha in red, OIII in green and blue"],
                      ["sho", "> SHO", "An SHO already mapped to colour: SII red, Ha green, OIII blue"],
                    ] as [ColourType, string, string][]
                  ).map(([t, label, title], i) => (
                    <button
                      key={t}
                      type="button"
                      className={i === 0 ? "terminal__prompt" : "terminal__alt"}
                      autoFocus={i === 0}
                      title={title}
                      onClick={() => {
                        const f = tiffAsk;
                        setTiffAsk(null);
                        void openStretchOn(f, { type: t });
                      }}
                    >
                      {label}
                    </button>
                  ))}
                  <button
                    type="button"
                    className="terminal__alt"
                    onClick={() => {
                      setTiffAsk(null);
                      backHomeIfEmpty();
                    }}
                  >
                    {"> cancel"}
                  </button>
                </div>
              </div>
            </div>
          )}
          {typeAsk && mode === "stretch" && stretchPath === typeAsk.path && (
            <div className="starnet-dialog" role="dialog" aria-modal="true" aria-label="How was this stack shot?" onKeyDown={(e) => e.stopPropagation()}>
              <div className="starnet-dialog__box terminal">
                <div className="terminal__line terminal__line--title">STACK // how was it shot?</div>
                <p>
                  <b>{typeAsk.path.split(/[\\/]/).pop()}</b> doesn't say which filter it was shot through, and its stars can't tell for
                  certain ({typeAsk.reason}).
                </p>
                <div className="starnet-dialog__actions">
                  {(
                    [
                      ["broadband", "> broadband", "Colour as shot (a UV/IR-cut or no filter)"],
                      ["ho", "> HO", "A dual-band (Ha + OIII) stack: Ha in red, OIII in green and blue"],
                      ["sho", "> SHO", "An SHO already mapped to colour: SII red, Ha green, OIII blue"],
                    ] as [ColourType, string, string][]
                  ).map(([t, label, title], i) => (
                    <button
                      key={t}
                      type="button"
                      className={i === 0 ? "terminal__prompt" : "terminal__alt"}
                      autoFocus={i === 0}
                      title={title}
                      onClick={() => {
                        typeAnswered.current.add(typeAsk.path);
                        setTypeAsk(null);
                        setStretchChoices((c) => ({ ...c, colourType: t }));
                      }}
                    >
                      {label}
                    </button>
                  ))}
                  <button
                    type="button"
                    className="terminal__alt"
                    title="Leave it as Broadband for now; it can be changed in Colour"
                    onClick={() => {
                      typeAnswered.current.add(typeAsk.path);
                      setTypeAsk(null);
                    }}
                  >
                    {"> later"}
                  </button>
                </div>
              </div>
            </div>
          )}
          {panelVisible && !home && !homeLayout && mode === "stretch" && (
            <div className="panel-dock" ref={dockRef}>
              <StretchPanel
                values={stretch}
                onChange={setStretch}
                choices={stretchChoices}
                onChoices={setStretchChoices}
                histogram={stretchHistogram}
                busy={stretchBusy}
                rendering={stretchRendering}
                preset={stretchPreset}
                onPreset={setStretchPreset}
                presetThumbs={presetThumbs}
                onGroupMenu={(name, x, y, reset) =>
                  setMenu({
                    x,
                    y,
                    items: [{ label: `Reset ${name} settings`, icon: <RotateCcw size={14} />, question: `Reset ${name} settings?`, onConfirm: reset }],
                  })
                }
                previewOn={stretchPreviewOn}
                onPreviewOn={setStretchPreviewOn}
                showNames={showNames}
                onToggleNames={toggleNames}
                surround={surround}
                onToggleSurround={toggleSurround}
                library={libraryView}
                active={mode === "stretch" && !libraryView}
                onToEdit={() => void stretchToEdit()}
                haFound={haFound}
                linesFound={linesFound}
                nbSet={nbSet}
                onHeld={setStretchHeld}
                dualBand={dualBandHere}
                shoFile={shoFileHere}
                soOnly={soOnlyHere}
                broadband={broadbandHere}
              />
            </div>
          )}
          {panelVisible && !home && !homeLayout && mode === "edit" && (
            <div className="panel-dock" ref={dockRef}>
            <BottomPanel
              astro={astro}
              ramp={
                timelapse
                  ? { name: RAMP_GROUP, letter: RAMP_KEY, sliders: RAMP_SLIDERS, values: tl.rampValues, onChange: tl.setRamp }
                  : undefined
              }
              mode={maskMode || hidden("creative") ? "raw" : panelMode}
              onMode={changePanelMode}
              tabletLink={hidden("streaming") ? undefined : <TabletLink folder={folder} path={currentPath} settings={engineSettings} settingsKey={engineKey} />}
              creativePanels={
                <CreativePanels
                  path={creativeShown ? currentPath : null}
                  showNames={showNames}
                  litPanel={creativePanel}
                  onLitPanel={setCreativePanel}
                  onGroupMenu={openPanelMenu}
                  heldId={held?.sliderId ?? null}
                  adjustRef={creativeAdjust}
                  scopeKey={scopeKey}
                  bokeh={creative.bokeh}
                  mist={creative.mist}
                  relight={creative.relight}
                  onChange={setBokeh}
                  onMist={setMist}
                  onRelight={setRelight}
                  onLight={setLight}
                  onAddLight={addLightTo}
                  photoKelvin={values.temperature}
                  onRemoveLight={removeLightFrom}
                  selectedLight={selectedLight}
                  onSelectLight={setSelectedLight}
                  findingDepth={findingDepth === currentPath}
                  showDepth={creativeShowDepth}
                  onShowDepth={() => setCreativeShowDepth((v) => !v)}
                  pickFocus={picker === "focus"}
                  onPickFocus={() => togglePicker("focus")}
                  bokehBrush={bokehBrush}
                  onBokehBrush={() => {
                    setPicker(null);
                    // One tool at a time: opening the brush closes Crop, Remove, Masks and Patch (before,
                    // the brush closed itself straight away while one of them was open).
                    setCropping(false);
                    setRemoving(false);
                    setGradientTool(false);
                    setPatchTool(false);
                    setBokehBrush((v) => !v);
                  }}
                  pickMistStart={picker === "mistStart"}
                  onPickMistStart={() => togglePicker("mistStart")}
                  pickSun={picker === "sun"}
                  onPickSun={() => togglePicker("sun")}
                  scopeDocked={creativeScopeDocked}
                  onScopeDocked={setCreativeScopeDocked}
                  relightScopeDocked={relightScopeDocked}
                  onRelightScopeDocked={setRelightScopeDocked}
                  scopeMounted={creativeShown}
                  focusControl={creativeFocus?.control ?? null}
                  focusMetres={creativeFocus?.metres ?? null}
                  zone={creativeZone}
                  onPlanes={setCreativePlanes}
                  onScopePick={pickFocusAtDepth}
                />
              }
              onGroupMenu={openPanelMenu}
              wbPicking={picker === "wb"}
              onPickWhiteBalance={() => togglePicker("wb")}
              values={panelValues}
              showSubject={subjectIndex >= 0 && !hidden("peopleMask")}
              noCreative={hidden("creative")}
              neutrals={panelNeutrals}
              mask={
                maskMode
                  ? {
                      defOf: maskSliderDef,
                      picked: pickedMask !== null,
                      showMask: maskShow,
                      onShowMask: () => setMaskShow((v) => !v),
                      invert: Boolean(pickedMask?.invert),
                      onInvert: () => {
                        const t = maskTarget.current;
                        if (!currentPath || !t) return;
                        record(currentPath, null);
                        setGradientsByPath((prev) => {
                          const list = [...(prev[currentPath] ?? [])];
                          if (!list[t.index]) return prev;
                          list[t.index] = { ...list[t.index], invert: !list[t.index].invert };
                          return { ...prev, [currentPath]: list };
                        });
                      },
                    }
                  : undefined
              }
              activeSliderId={held?.sliderId ?? null}
              selectedPanel={selectedPanel}
              onSelectPanel={setSelectedPanel}
              creativeFocus={creativePanel !== null}
              picks={picks}
              onPicks={onPicks}
              showNames={showNames}
              onToggleNames={toggleNames}
              surround={surround}
              onToggleSurround={toggleSurround}
              library={libraryView}
              curves={curves}
              histogram={histogram}
              shotLabel={shotLabel}
              grade={grade}
              onChange={setSlider}
              onCurvesChange={setCurves}
              onGradeChange={setGrade}
              mixer={mixer}
              onMixerChange={setMixer}
              onToggleBw={toggleBw}
              autoBusy={autoBusy}
              autoActive={autoActive}
              onAutoLevel={() => void runAutoTransform("level")}
              onAutoKeystone={() => void runAutoTransform("keystone")}
            />
            </div>
          )}
      </div>
      )}
      {renderAsk && timelapse && (
        <RenderPanel
          frames={tl.frames.length}
          video={tl.video}
          onVideo={tl.setVideo}
          ffmpeg={hasFfmpeg}
          stale={tl.stale}
          state={tlRender}
          onRender={() => void startRender()}
          onCancel={cancelRender}
          onClose={closeRender}
        />
      )}
      {/* Export: RapidRetouch's dialog (its styles are scoped to .rapidretouch), RapidOne's engine. */}
      {stackAsk && (
        // From Stretch to Stack (Chris, 1 Dec): a new stack; the current one's 32-bit data saved as a FITS first.
        <div className="starnet-dialog" role="dialog" aria-modal="true" aria-label="Stack a new photo" onKeyDown={(e) => e.stopPropagation()}>
          <div className="starnet-dialog__box terminal stretch-warning">
            <div className="terminal__line terminal__line--title">
              <AlertTriangle size={15} /> STACK A NEW PHOTO?
            </div>
            <p>
              {/\.(fit|fits|fts)$/i.test(stackAsk) ? (
                <>
                  The current stack, <b>{stackAsk.split(/[\\/]/).pop()}</b>, stays in its folder as it is, so you can come back to stretch it later.
                </>
              ) : (
                <>
                  The current stack's 32-bit data will be saved to its folder as a FITS file (
                  <b>{stackAsk.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, ".fits")}</b>), so you can come back to stretch it later.
                </>
              )}
            </p>
            <div className="starnet-dialog__actions">
              <button
                type="button"
                className="terminal__prompt"
                autoFocus
                onClick={async () => {
                  const path = stackAsk;
                  setStackAsk(null);
                  try {
                    const f = await astroKeepFits(path);
                    setNotice(`Saved ${f.split(/[\\/]/).pop()}`);
                  } catch (e) {
                    setError(`Couldn't save the FITS: ${e}`);
                    return;
                  }
                  openAstro("stack");
                }}
              >
                {"> stack a new photo"}
              </button>
              <button type="button" className="terminal__alt" onClick={() => setStackAsk(null)}>
                {"> stay in Stretch"}
              </button>
            </div>
          </div>
        </div>
      )}
      {timelapseGate && (
        <TestingAccessDialog
          title="TIMELAPSE // testing"
          label="Timelapse testing access"
          release="Official release: New Year's Eve 2026."
          check={timelapseAccessTry}
          onCancel={() => setTimelapseGate(false)}
          onUnlock={() => {
            try {
              localStorage.setItem(TIMELAPSE_ACCESS_KEY, "1");
            } catch {
              // No storage: asked again next time.
            }
            setTimelapseGate(false);
            setHomeMode("timelapse");
          }}
        />
      )}
      {stretchReturn && (
        // Back to Stretch from a rendered picture (Chris, 1 Dec): a fresh render from the kept FITS, or,
        // with none kept, why it can't be stretched again.
        <div className="starnet-dialog" role="dialog" aria-modal="true" aria-label="Back to Stretch" onKeyDown={(e) => e.stopPropagation()}>
          <div className="starnet-dialog__box terminal stretch-warning">
            <div className="terminal__line terminal__line--title">
              <AlertTriangle size={15} /> {stretchReturn.fits ? "WARNING // already stretched" : "WARNING // can't stretch again"}
            </div>
            {stretchReturn.fits ? (
              <>
                <p>
                  <b>{stretchReturn.tif.split(/[\\/]/).pop()}</b> is already stretched. Stretch will start again from its 32-bit copy,{" "}
                  <b>{stretchReturn.fits.split(/[\\/]/).pop()}</b>, and the next render goes to the folder as a fresh file beside it (this one stays as it is).
                </p>
                <div className="starnet-dialog__actions">
                  <button
                    type="button"
                    className="terminal__prompt"
                    autoFocus
                    onClick={() => {
                      const fits = stretchReturn.fits;
                      setStretchReturn(null);
                      // Back from Edit starts fresh (Chris, 9 Dec): every setting reset, GraXpert and StarNet off.
                      if (fits) stretchFresh.current = fits;
                      pickMode("stretch");
                      // After the switch (which keeps the selection), Stretch works from the FITS.
                      window.setTimeout(() => setStretchSource(fits), 0);
                    }}
                  >
                    {"> stretch again from the FITS"}
                  </button>
                  <button type="button" className="terminal__alt" onClick={() => setStretchReturn(null)}>
                    {"> stay in Edit"}
                  </button>
                </div>
              </>
            ) : (
              <>
                <p>
                  <b>{stretchReturn.tif.split(/[\\/]/).pop()}</b> is already stretched, and its 32-bit data wasn't kept ("Also keep a 32-bit FITS copy" was
                  unticked when it was rendered). To stretch it afresh, stack the frames again in Stack.
                </p>
                <div className="starnet-dialog__actions">
                  <button
                    type="button"
                    className="terminal__prompt"
                    autoFocus
                    onClick={() => {
                      setStretchReturn(null);
                      pickMode("stack");
                    }}
                  >
                    {"> restack in Stack"}
                  </button>
                  <button type="button" className="terminal__alt" onClick={() => setStretchReturn(null)}>
                    {"> stay in Edit"}
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
      )}
      {flyNeedsLayers &&
        createPortal(
          <div className="starnet-dialog" role="dialog" aria-modal="true" aria-label="3D Fly-through needs a layered TIFF" onClick={() => setFlyNeedsLayers(false)}>
            <div
              className="starnet-dialog__box terminal flythrough-needs"
              tabIndex={-1}
              ref={(el) => el?.focus()}
              onClick={(e) => e.stopPropagation()}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === "Escape" || e.key === "Enter") setFlyNeedsLayers(false);
              }}
            >
              <div className="terminal__line terminal__line--title">3D FLY-THROUGH // needs a layered TIFF</div>
              <p>Select the layered TIFF that Stretch saved (Nebula and Stars layers) to make a fly-through video.</p>
              <div className="starnet-dialog__actions">
                <button type="button" className="terminal__prompt" onClick={() => setFlyNeedsLayers(false)}>
                  {"> ok"}
                </button>
              </div>
            </div>
          </div>,
          document.body,
        )}
      {flyThrough && (
        <FlyThroughDialog path={flyThrough.path} layers={flyThrough.layers} onClose={() => setFlyThrough(null)} />
      )}
      {exporter.dialog && (
        <div
          className="rapidretouch"
          style={{ height: 0, background: "none" }}
          // Typing in the dialog (a capital in a file name, say) isn't a shortcut: its keys stop here.
          onKeyDown={(e) => e.stopPropagation()}
          onKeyUp={(e) => e.stopPropagation()}
        >
          <ExportDialog {...exporter.dialog} />
        </div>
      )}
      {/* Astro mode's Stack and Stretch tabs (screens and settings, no processing yet). */}
      {mode === "stack" && (
        <StackTab
          session={stackSession}
          onSession={setStackSession}
          result={stackResult}
          onResult={setStackResult}
          onGroupMenu={(name, x, y, reset) =>
            setMenu({ x, y, items: [{ label: `Reset ${name} settings`, icon: <RotateCcw size={14} />, question: `Reset ${name} settings?`, onConfirm: reset }] })
          }
          onStacked={(r, combine) => {
            // The stack lands in Stretch's library: its folder opened there, at the stack (Chris, 1 Dec).
            // Stack stays on screen until the stack is the open photo, then Stretch: switching first showed
            // Stretch's empty tunnel while the folder was read (Chris, 7 Dec: "the tunnel flashes").
            if (r) {
              const dir = r.tif.replace(/[\\/][^\\/]*$/, "");
              setResumePhoto(r.tif);
              setStretchWhenOpen(r.tif);
              void loadFolder(dir, true);
              // Auto-combine multiple stacks (Chris, 15 Dec): this run's stacks straight on to Combine, once Stretch is up.
              if (combine && combine.length > 1) {
                setAutoCombine({ path: r.tif, files: combine });
                return;
              }
              // Other stacks in its folder (its partners from this run, or earlier sessions'): asked whether to
              // include them, then Combine filled in, to check (Chris, 10 Dec).
              void folderStacks(r.tif).then((others) => {
                if (others.length > 0) setIncludeAsk({ path: r.tif, others, single: null });
              });
            } else pickMode("stretch");
          }}
        />
      )}
      {/* The Cull and Retouch screens (RapidCulling / RapidRetouch modules). */}
      {visited.cull && (
        <div className="module-host" style={{ display: mode === "cull" ? undefined : "none" }}>
          <RapidCulling
            active={mode === "cull"}
            folder={folder}
            onFolderChange={(f) => {
              if (f !== folder) void loadFolder(f);
            }}
          />
        </div>
      )}
      {visited.retouch && (
        <div className="module-host" style={{ display: mode === "retouch" ? undefined : "none" }}>
          <RapidRetouch
            appIcon={rapidOneIcon}
            // Active while the Retouch tab is the one chosen (and not the Home screen): a moment
            // with no current photo (the list changing) isn't leaving the tab, and must not hand the photo back.
            active={chosenMode === "retouch" && !home}
            folder={folder}
            photo={handoff?.path === currentPath ? handoff.tif : null}
            photoVersion={handoff?.key}
            gradedInput
            photoSource={handoff?.path === currentPath ? currentPath : null}
            // The same photos, view and filter as Edit's filmstrip; a click
            // makes it the current photo, which hands it over graded.
            library={{
              photos: photos.map((p) => ({ source: p.path, thumb: p.thumbBase64 })),
              header: (
                <StripFilterBar
                  filter={stripFilter}
                  onFilter={setStripFilter}
                  counts={stripCounts}
                  shown={photos.length}
                  total={allPhotos.length}
                  viewSwitch={viewSwitch}
                />
              ),
              current: currentPath,
              onOpen: (source) => setCurrentPath(source),
              preview:
                engineReady && preview && currentPath
                  ? { source: currentPath, image: preview.imageBase64, width: preview.width, height: preview.height }
                  : null,
              requestFile: requestHandoff,
              prepareFile: prepareHandoff,
            }}
            toolbarSlots={{ left: retouchLeft, right: retouchRight, status: retouchStatus }}
            handBack={handBack}
          />
          {handoffBusy && <div className="handoff-busy">Preparing the graded photo for Retouch…</div>}
        </div>
      )}
      {mode === "edit" && !panelVisible && held && SLIDERS_BY_ID[held.sliderId] && (
        <div className="held-toast">
          {SLIDERS_BY_ID[held.sliderId].label}: {formatValue(SLIDERS_BY_ID[held.sliderId], values[held.sliderId])}
        </div>
      )}
    </div>
    </HomeModeContext.Provider>
  );
}

/** A mode's testing access: the code, and when it's released. Timelapse's only since astro's was removed (Chris, 22 Dec). */
function TestingAccessDialog({
  onUnlock,
  onCancel,
  title,
  label,
  release,
  check,
}: {
  onUnlock: () => void;
  onCancel: () => void;
  title: string;
  label: string;
  release: string;
  check: (code: string) => Promise<boolean>;
}) {
  const [code, setCode] = useState("");
  const [wrong, setWrong] = useState(false);
  const tryCode = () => {
    void check(code)
      .then((ok) => (ok ? onUnlock() : setWrong(true)))
      .catch(() => setWrong(true));
  };
  return (
    <div className="starnet-dialog" role="dialog" aria-modal="true" aria-label={label} onKeyDown={(e) => e.stopPropagation()}>
      <div className="starnet-dialog__box terminal">
        <div className="terminal__line terminal__line--title">{title}</div>
        <p>{release}</p>
        <p>Enter testing access code</p>
        <input
          type="text"
          className="testing-access__input"
          value={code}
          autoFocus
          spellCheck={false}
          onChange={(e) => {
            setCode(e.target.value);
            setWrong(false);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") tryCode();
            if (e.key === "Escape") onCancel();
          }}
          aria-label="Testing access code"
        />
        {wrong && <p className="stack-run__line--rejected">That code isn't right.</p>}
        <div className="starnet-dialog__actions">
          <button type="button" className="terminal__prompt" onClick={tryCode}>
            {"> enter"}
          </button>
          <button type="button" className="terminal__alt" onClick={onCancel}>
            {"> back"}
          </button>
        </div>
      </div>
    </div>
  );
}
