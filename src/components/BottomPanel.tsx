import type { ReactNode } from "react";
import { Building2, Pipette, Ruler } from "lucide-react";
import { ASTRO_SLIDERS, BW_OFF, PANEL_ORDER, panelKey, SLIDER_GROUPS, type Adjustments, type SliderGroup } from "../adjustments";
import type { Curves } from "../curves";
import type { Grade } from "../grade";
import type { Histogram } from "../histogram";
import type { Mixer } from "../mixer";
import CurvesPanel from "./CurvesPanel";
import CalibrationPanel from "./CalibrationPanel";
import { pickHint, type PanelPicks } from "../panelKeys";
import ColourMixer from "./ColourMixer";
import GradeWheels from "./GradeWheels";
import VSlider from "./VSlider";
import { CircleDashed } from "lucide-react";
import DenoiseIcon from "./DenoiseIcon";
import type { SliderDef } from "../adjustments";


/**
 * Lightroom's name for each panel RapidOne calls something else, shown in
 * brackets on hover ("Definition (Presence)") so Lightroom users can map them.
 */
const LIGHTROOM_NAMES: Record<string, string> = {
  Definition: "Presence",
  Curves: "Tone Curve",
  Keystone: "Transform",
  Mixer: "Color Mixer",
  Grade: "Color Grading",
  "Fine tuning": "Calibration",
  Sharpen: "Detail",
};

export function PanelTitle({ name, letter }: { name: string; letter?: string }) {
  const lightroom = LIGHTROOM_NAMES[name];
  const key = letter ?? panelKey(name);
  // Gold, underlined letter = the group's key (its first).
  const at = Math.max(0, name.toUpperCase().indexOf(key));
  return (
    <h3 className="panel__title" title={`${lightroom ? `${name} (also called ${lightroom})` : name}\nClick, or Shift+${key}, selects it; Esc, Shift+${key} or a click on this title again leaves`}>
      {name.slice(0, at)}
      <span className="panel__key">{name[at]}</span>
      {name.slice(at + 1)}
    </h3>
  );
}

const GROUPS_BY_NAME: Record<string, SliderGroup> = Object.fromEntries(SLIDER_GROUPS.map((g) => [g.name, g]));

/** The group a slider belongs to, for the lit-up group while its key is held. */
function groupOf(sliderId: string | null | undefined): string | null {
  if (!sliderId) return null;
  return SLIDER_GROUPS.find((g) => g.sliders.some((d) => d.id === sliderId))?.name ?? null;
}


export type PanelMode = "raw" | "creative";

const PANEL_MODES: { id: PanelMode; label: string; title: string }[] = [
  { id: "raw", label: "RAW", title: "RAW: the photo's own adjustments (what the bottom panel has always shown)" },
  { id: "creative", label: "Creative", title: "Creative: Depth, Bokeh and Mist, from the photo's own depth" },
];

interface Props {
  values: Adjustments;
  /** Per-photo neutral values (Temperature/Tint start at the as-shot white balance). */
  neutrals: Adjustments;
  activeSliderId: string | null;
  /** The panel selected by its letter key: lit up, the others dimmed. */
  selectedPanel: string | null;
  /** Select a panel by clicking it (null: deselect). */
  onSelectPanel: (name: string | null) => void;
  /** A Creative panel is selected (lit by CreativePanels), so the others dim. */
  creativeFocus: boolean;
  showNames: boolean;
  /** The tick boxes at the left of the W/B group: short slider names, and the D65 corridor lines and glow round the photo. */
  onToggleNames: () => void;
  surround: boolean;
  onToggleSurround: () => void;
  curves: Curves;
  histogram: Histogram | null;
  /** The photo's ISO and aperture ("ISO 3200 · f/2.8"), in Curves' corner. */
  shotLabel?: string | null;
  grade: Grade;
  mixer: Mixer;
  onChange: (id: string, value: number) => void;
  onCurvesChange: (curves: Curves) => void;
  onGradeChange: (grade: Grade) => void;
  onMixerChange: (mixer: Mixer) => void;
  /** The BW button beside Definition: black and white on or off (`values.bw`). */
  onToggleBw: () => void;
  /** Which auto transform is measuring right now, if any. */
  autoBusy: "level" | "keystone" | null;
  /** Which auto straighten this photo has (lit; clicking it again turns it off). */
  autoActive: "level" | "keystone" | null;
  onAutoLevel: () => void;
  onAutoKeystone: () => void;
  /** What's picked inside the Mixer, Grade, Fine tuning and Curves panels. */
  picks: PanelPicks;
  onPicks: (p: Partial<PanelPicks>) => void;
  /** A mask tool is open: the sliders masks have act on the picked mask (`values` holds its
   *  numbers for them), the others are greyed out; the tick boxes are Show mask and Invert. */
  /** RAW (today's panels) or Creative (Depth and Bokeh). */
  mode: PanelMode;
  onMode: (mode: PanelMode) => void;
  /** The Creative tab's panels, made by App (kept mounted so switching never flickers). */
  creativePanels: ReactNode;
  /** The QR button for editing on a tablet, under RAW / Creative. */
  tabletLink?: ReactNode;
  /** The white balance picker is waiting for a click on the photo; the W/B heading's button starts or stops it. */
  wbPicking?: boolean;
  onPickWhiteBalance?: () => void;
  /** A right-click on a group (its name): its menu (Reset its settings). */
  onGroupMenu?: (name: string, x: number, y: number) => void;
  /** Astro mode: its own sliders (Cast) show; photography never sees them (Chris, 8 Dec). */
  astro?: boolean;
  /** Timelapse only: the Ramp group (its own settings, not the photo's), first in the panel. */
  ramp?: { name: string; letter: string; sliders: SliderDef[]; values: Record<string, number>; onChange: (id: string, value: number) => void };
  /** The photo has a subject mask: the People Mask group (its Exposure and Contrast) shows. */
  showSubject?: boolean;
  /** Astro mode's Edit: no RAW | Creative switch (RAW panels only). */
  noCreative?: boolean;
  /** Edit is in library (grid) view: the Names and D65 Glow tick boxes don't apply there, so they hide. */
  library?: boolean;
  mask?: {
    /** The slider as the mask uses it, or null (greyed out). */
    defOf: (def: SliderDef) => SliderDef | null;
    /** A mask is picked (otherwise every slider is greyed out). */
    picked: boolean;
    showMask: boolean;
    onShowMask: () => void;
    invert: boolean;
    onInvert: () => void;
  };
}

/**
 * The short Resolve-style panel: every group side by side, no scrolling,
 * in PANEL_ORDER. Curves also replaces a separate Levels tool.
 */
export default function BottomPanel({
  values,
  neutrals,
  activeSliderId,
  selectedPanel,
  onSelectPanel,
  creativeFocus,
  showNames,
  onToggleNames,
  surround,
  onToggleSurround,
  curves,
  histogram,
  shotLabel,
  grade,
  mixer,
  onChange,
  onCurvesChange,
  onGradeChange,
  onMixerChange,
  onToggleBw,
  autoBusy,
  autoActive,
  onAutoLevel,
  onAutoKeystone,
  picks,
  onPicks,
  mode,
  onMode,
  creativePanels,
  tabletLink,
  mask,
  library = false,
  showSubject = false,
  noCreative = false,
  onGroupMenu,
  astro = false,
  ramp,
  wbPicking = false,
  onPickWhiteBalance,
}: Props) {
  const bw = Boolean(values.bw);

  const special: Record<string, ReactNode> = {
    Curves: (
      <CurvesPanel
        curves={curves}
        histogram={histogram}
        shotLabel={shotLabel}
        onChange={onCurvesChange}
        values={values}
        neutrals={neutrals}
        activeSliderId={activeSliderId}
        showNames={showNames}
        onSliderChange={onChange}
        tab={picks.curvesTab}
        onTab={(curvesTab) => onPicks({ curvesTab })}
      />
    ),
    Mixer: (
      <ColourMixer
        mixer={mixer}
        bw={bw && !mask}
        showNames={showNames}
        onChange={onMixerChange}
        band={picks.mixerBand}
        onBand={(mixerBand) => onPicks({ mixerBand })}
        activeSliderId={activeSliderId}
      />
    ),
    Grade: (
      <GradeWheels
        grade={grade}
        showNames={showNames}
        onChange={onGradeChange}
        range={picks.gradeRange}
        onRange={(gradeRange) => onPicks({ gradeRange })}
        activeSliderId={activeSliderId}
      />
    ),
  };

  const lit = selectedPanel ?? groupOf(activeSliderId);
  // A click anywhere in a panel selects it, as Shift + its letter does; a
  // click on the title of the selected panel deselects it.
  const pick = (name: string, e: React.PointerEvent) => {
    const onTitle = (e.target as HTMLElement).closest(".panel__title");
    onSelectPanel(onTitle && selectedPanel === name ? null : name);
  };
  // With a mask tool open, a group with none of the masks' sliders is greyed out whole.
  const maskHas = (name: string) =>
    Boolean(mask?.picked) && Boolean(GROUPS_BY_NAME[name]?.sliders.some((d) => mask?.defOf(d)));
  const groupClass = (name: string) =>
    `panel__group${lit === name ? " panel__group--lit" : ""}${mask && !maskHas(name) ? " panel__group--off" : ""}`;

  return (
    <>
      {/* The tick boxes, in a slim row on the loupe's bottom edge just above the panel, so the panel has its width for sliders.
          With a mask tool open, hidden (Show mask and each layer's Invert are in the mask layers panel), and in library
          view, where neither applies (Chris, 15 Nov): hidden, not removed, as a fresh element flickers in WebKitGTK's drawing. */}
      {(
        <div className="panel__options panel__options--float" style={mask || library ? { visibility: "hidden" } : undefined} aria-hidden={mask || library ? true : undefined}>
          <label className="check" title="Show short names under the sliders (off: two letters, narrower)">
            <input type="checkbox" checked={showNames} onChange={onToggleNames} aria-label="Names" />
            {<span>Names</span>}
          </label>
          <label className="check" title="Neutral D65 corridor lines and halo round the photo (off: plain dark surround)">
            <input type="checkbox" checked={surround} onChange={onToggleSurround} aria-label="D65 Glow" />
            {<span>D65 Glow</span>}
          </label>
        </div>
      )}
    <div className={`panel${(mode === "creative" ? creativeFocus : lit) ? " panel--focus" : ""}`}>
      {/* RAW | Creative, a narrow column right beside the first panel (reading bottom to top). */}
      <div className="panel-switch-col">
      <div className="modeswitch panel-switch" role="tablist" aria-label="RAW or Creative panels" hidden={noCreative}>
        <span className="modeswitch__slider" style={{ transform: `translateY(${mode === "creative" ? 100 : 0}%)` }} aria-hidden="true" />
        {PANEL_MODES.map((m) => (
          <button
            key={m.id}
            type="button"
            role="tab"
            aria-selected={mode === m.id}
            className={`modeswitch__option${mode === m.id ? " modeswitch__option--on" : ""}`}
            onClick={(e) => {
              // As ModeSwitch: a mouse click mustn't leave it focused.
              if (e.detail > 0) e.currentTarget.blur();
              onMode(m.id);
            }}
            title={m.title}
          >
            <span>{m.label}</span>
          </button>
        ))}
      </div>
      {tabletLink}
      </div>
      <div className="panel__set" hidden={mode === "creative"}>
      {ramp && (
        // Timelapse's Ramp group, laid out as every other group (underlined letter, Shift + it selects it).
        <section className={groupClass(ramp.name)} data-group={ramp.name} onPointerDown={(e) => pick(ramp.name, e)}>
          <PanelTitle name={ramp.name} letter={ramp.letter} />
          <div className="panel__sliders">
            {ramp.sliders.map((def) => (
              <VSlider
                key={def.id}
                def={def}
                value={ramp.values[def.id]}
                neutral={def.neutral}
                active={activeSliderId === def.id}
                showName={showNames}
                onChange={(v) => ramp.onChange(def.id, v)}
              />
            ))}
          </div>
        </section>
      )}
      {PANEL_ORDER.map((name) => {
        if (special[name]) {
          return (
            <section key={name} className={groupClass(name)} data-group={name}
              onPointerDown={(e) => pick(name, e)}
              onContextMenu={(e) => {
                e.preventDefault();
                onGroupMenu?.(name, e.clientX, e.clientY);
              }}
            >
              <PanelTitle name={name} />
              {special[name]}
            </section>
          );
        }
        const group = GROUPS_BY_NAME[name];
        return (
          <section key={name} className={groupClass(name)} data-group={name}
              // Kept, only hidden, without a subject mask: a fresh element flickers in WebKitGTK's drawing.
              hidden={name === "People Mask" && !showSubject}
              onPointerDown={(e) => pick(name, e)}
              onContextMenu={(e) => {
                e.preventDefault();
                onGroupMenu?.(name, e.clientX, e.clientY);
              }}
            >
            {group.name === "Keystone" ? (
              // Small icon-only auto level / auto keystone buttons share the heading row so the sliders
              // below keep the same height as every other group.
              <div className="panel__title-row">
                <PanelTitle name={group.name} />
                <button
                  type="button"
                  className={`mini-btn${autoBusy === "level" ? " mini-btn--busy" : ""}${autoActive === "level" ? " mini-btn--on" : ""}`}
                  onClick={onAutoLevel}
                  disabled={autoBusy !== null}
                  title={autoActive === "level" ? "Auto level is on: click to turn it off" : "Auto level: straighten the horizon or verticals"}
                  aria-label="Auto level"
                  aria-pressed={autoActive === "level"}
                >
                  <Ruler size={12} />
                </button>
                <button
                  type="button"
                  className={`mini-btn${autoBusy === "keystone" ? " mini-btn--busy" : ""}${autoActive === "keystone" ? " mini-btn--on" : ""}`}
                  onClick={onAutoKeystone}
                  disabled={autoBusy !== null}
                  title={autoActive === "keystone" ? "Auto keystone is on: click to turn it off" : "Auto keystone: straighten converging verticals (also levels)"}
                  aria-label="Auto keystone"
                  aria-pressed={autoActive === "keystone"}
                >
                  <Building2 size={12} />
                </button>
              </div>
            ) : group.name === "W/B" && onPickWhiteBalance ? (
              // Lightroom's White Balance Selector: click it, then something neutral on the photo.
              <div className="panel__title-row">
                <PanelTitle name={group.name} />
                <button
                  type="button"
                  className={`mini-btn${wbPicking ? " mini-btn--on" : ""}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onPickWhiteBalance();
                  }}
                  disabled={Boolean(mask)}
                  title={wbPicking ? "Click something neutral grey or white on the photo (Esc to cancel)" : "White balance picker: click something on the photo that should be neutral"}
                  aria-label="White balance picker"
                  aria-pressed={wbPicking}
                >
                  <Pipette size={12} />
                </button>
              </div>
            ) : group.name === "Definition" ? (
              // Black and white, the Mixer's Luminance still setting how light each colour's grey is (Chris, 24 Dec).
              <div className="panel__title-row panel__title-row--bw">
                <PanelTitle name={group.name} />
                <button
                  type="button"
                  className={`mini-btn bw-btn${bw ? " bw-btn--on" : ""}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onToggleBw();
                  }}
                  disabled={Boolean(mask)}
                  title={`${bw ? "Black and white is on: click to bring the colour back" : "Black and white: the Mixer's Luminance then makes each colour's grey lighter or darker"}\n${pickHint("Definition", "B")}`}
                  aria-label="Black and white"
                  aria-pressed={bw}
                >
                  <span className="bw-btn__key">B</span>
                  <span>W</span>
                </button>
              </div>
            ) : group.name === "Effects" ? (
              // The legacy (Lightroom) vignette: its switch beside the title puts its sliders in the group
              // in place of the adaptive vignette's (lit while the photo has a legacy vignette).
              <div className="panel__title-row">
                <PanelTitle name={group.name} />
                <button
                  type="button"
                  className={`mini-btn${picks.legacyVignette ? " mini-btn--on" : ""}${(values.vignette ?? 0) !== 0 ? " mini-btn--used" : ""}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onPicks({ legacyVignette: !picks.legacyVignette });
                  }}
                  title={picks.legacyVignette ? "Back to the adaptive vignette's slider" : "Legacy vignette: its Amount, Midpoint, Roundness, Feather and Highlights here"}
                  aria-label="Legacy vignette"
                  aria-pressed={Boolean(picks.legacyVignette)}
                >
                  <CircleDashed size={12} />
                </button>
              </div>
            ) : group.name === "Sharpen" ? (
              // Colour noise reduction: its switch beside the title adds the slider to the group. It's on
              // for every RAW whether shown or not, so the ring only marks a value other than the photo's default.
              <div className="panel__title-row">
                <PanelTitle name={group.name} />
                <button
                  type="button"
                  className={`mini-btn${picks.legacyNoise ? " mini-btn--on" : ""}${values.colourNoise !== neutrals.colourNoise ? " mini-btn--used" : ""}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    onPicks({ legacyNoise: !picks.legacyNoise });
                  }}
                  title={picks.legacyNoise ? "Hide Colour noise reduction" : "Legacy noise: colour noise reduction, 25 on every RAW, smooths colour speckle only"}
                  aria-label="Legacy noise"
                  aria-pressed={Boolean(picks.legacyNoise)}
                >
                  <DenoiseIcon size={12} colour />
                </button>
              </div>
            ) : (
              <PanelTitle name={group.name} />
            )}
            <div className="panel__sliders">
              {group.name === "Fine tuning" ? (
                <CalibrationPanel
                  values={values}
                  activeSliderId={activeSliderId}
                  showNames={showNames}
                  onChange={onChange}
                  primary={picks.calPrimary}
                  onPrimary={(calPrimary) => onPicks({ calPrimary })}
                />
              ) : (
                (group.name === "Effects" && picks.legacyVignette
                  ? [...GROUPS_BY_NAME["Legacy vignette"].sliders, ...group.sliders.filter((d) => d.id !== "adaptiveVignette")]
                  : group.name === "Sharpen" && picks.legacyNoise
                    ? [...group.sliders, ...GROUPS_BY_NAME["Legacy noise"].sliders]
                    : group.sliders
                )
                  // Astro-only sliders: hidden (never greyed) outside astro and while a mask tool is open.
                  .filter((def) => (astro && !mask) || !ASTRO_SLIDERS.has(def.id))
                  .map((def) => {
                  // A mask tool open: the mask's version of the slider, or greyed out.
                  const md = mask ? (mask.picked ? mask.defOf(def) : null) : def;
                  if (bw && !mask && BW_OFF.has(def.id))
                    // Black and white: no colour for it to act on. Its value stays, for when the colour is back.
                    return (
                      <div key={def.id} className="vslider-off" aria-disabled="true">
                        <VSlider def={def} value={values[def.id]} neutral={neutrals[def.id]} active={false} showName={showNames} onChange={() => {}} />
                      </div>
                    );
                  return md ? (
                    <VSlider
                      key={def.id}
                      def={md}
                      value={values[def.id]}
                      neutral={mask ? 0 : neutrals[def.id]}
                      active={activeSliderId === def.id}
                      showName={showNames}
                      onChange={(v) => onChange(def.id, v)}
                    />
                  ) : (
                    <div key={def.id} className="vslider-off" aria-disabled="true">
                      <VSlider def={def} value={neutrals[def.id]} neutral={neutrals[def.id]} active={false} showName={showNames} onChange={() => {}} />
                    </div>
                  );
                })
              )}
            </div>
          </section>
        );
      })}
      </div>
      <div className="panel__set" hidden={mode === "raw"}>
        {creativePanels}
      </div>
    </div>
    </>
  );
}
