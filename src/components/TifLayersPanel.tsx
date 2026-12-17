import { Eye, EyeOff } from "lucide-react";
import { BarGrip, useFloatingBar } from "../floatingBar";
import type { TifLayer } from "../api";

/**
 * Astro mode's TIF layers (Chris, 6 Dec): the layers of Stretch's layered TIFF, listed like the
 * masks' layers panel, top layer first. Each has its eye (shown or not in the picture); a click picks
 * the one layer the bottom panel's sliders edit (one at a time, Chris 6 Dec). Both, on top (Chris,
 * 11 Dec), edits the layers as put together: its sliders, masks and Patch work on that picture.
 * Photography never shows it.
 */
export default function TifLayersPanel({
  layers,
  selected,
  hidden,
  onSelect,
  onToggle,
}: {
  /** Bottom first, as the file holds them, then Both (blend "adjust"). */
  layers: TifLayer[];
  selected: string;
  hidden: string[];
  onSelect: (name: string) => void;
  onToggle: (name: string) => void;
}) {
  const box = useFloatingBar("tifLayers");
  const blendLabel = (b: string) => (b === "adjust" ? "" : b === "screen" ? "Screen" : b === "soft" ? "Soft" : "Normal");
  return (
    <div ref={box.ref} style={box.style} className="masklayers tiflayers" onPointerDown={(e) => e.stopPropagation()}>
      <div className="masklayers__title">
        <span className="masklayers__name">
          <BarGrip bar={box} />
          {/* One span: a flex parent with a gap would split "TIF L ayers" (Chris, 7 Dec). */}
          <span>
            TIF <span className="panel__key">L</span>ayers
          </span>
        </span>
      </div>
      {[...layers].reverse().map((l) => {
        const on = l.name === selected;
        const off = hidden.includes(l.name);
        return (
          <div key={l.name} className={`masklayers__mask${on ? " is-on" : ""}`}>
            <div
              className="masklayers__row masklayers__row--mask"
              onClick={() => onSelect(l.name)}
              title={
                l.blend === "adjust"
                  ? on
                    ? "Both: the sliders below, masks and Patch edit all the layers together"
                    : "Edit all the layers together with the sliders below, masks and Patch"
                  : on
                    ? `${l.name}: the sliders below edit this layer`
                    : `Edit ${l.name} with the sliders below`
              }
            >
              <button
                type="button"
                className={off ? "masklayers__eye is-off" : "masklayers__eye"}
                title={off ? `Show ${l.name}` : `Hide ${l.name}`}
                aria-label={off ? `Show ${l.name}` : `Hide ${l.name}`}
                onClick={(e) => {
                  e.stopPropagation();
                  onToggle(l.name);
                }}
              >
                {off ? <EyeOff size={12} /> : <Eye size={12} />}
              </button>
              <span className={off ? "masklayers__name is-off" : "masklayers__name"}>{l.name}</span>
              <span className="tiflayers__blend">{blendLabel(l.blend)}</span>
            </div>
          </div>
        );
      })}
    </div>
  );
}
