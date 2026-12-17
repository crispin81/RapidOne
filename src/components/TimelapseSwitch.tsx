/**
 * Timelapse's top switch (Chris, 15 Dec), where photography shows Cull | Edit | Retouch: Standard |
 * Holy Grail. Both are the same Edit screen; Holy Grail (day-to-night exposure steps) isn't built yet,
 * so it shows "(coming soon)", greyed out and not clickable, as astro Stack's Landscape does (an agreed
 * exception to hide-don't-grey).
 */
export function TimelapseSwitch() {
  return (
    <div className="modeswitch stack-kind stack-kind--soon timelapse-kind" role="tablist" aria-label="Timelapse kind">
      <span className="modeswitch__slider" aria-hidden="true" />
      <button type="button" role="tab" aria-selected className="modeswitch__option modeswitch__option--on" title="Standard: keyframes ramped across the frames, with Deflicker">
        <span>Standard</span>
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={false}
        disabled
        aria-disabled
        className="modeswitch__option modeswitch__option--soon"
        title="Holy Grail: day-to-night sequences shot with changing exposure: coming soon"
      >
        <span>Holy Grail</span>
        <small className="stack-kind__soon">(coming soon)</small>
      </button>
    </div>
  );
}
