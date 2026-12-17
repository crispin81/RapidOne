/**
 * The persona switch (after Affinity's): Cull | Edit | Retouch, centred in the
 * top bar, with hexagonal ends and a lit hexagonal slider that glides to the
 * chosen one. Cull and Retouch are Chris's RapidCulling and RapidRetouch,
 * embedded as modules; Edit is RapidOne's own editor. In Astro mode the same
 * switch reads Stack | Stretch | Edit.
 */

export type Mode = "cull" | "edit" | "retouch" | "stack" | "stretch";

export const MODES: { id: Mode; label: string }[] = [
  { id: "cull", label: "Cull" },
  { id: "edit", label: "Edit" },
  { id: "retouch", label: "Retouch" },
];

export const ASTRO_MODES: { id: Mode; label: string }[] = [
  { id: "stack", label: "Stack" },
  { id: "stretch", label: "Stretch" },
  { id: "edit", label: "Edit" },
];

export default function ModeSwitch({
  mode,
  onMode,
  modes = MODES,
}: {
  mode: Mode;
  onMode: (m: Mode) => void;
  modes?: { id: Mode; label: string }[];
}) {
  const index = Math.max(0, modes.findIndex((m) => m.id === mode));
  return (
    <div className="modeswitch" role="tablist" aria-label="Mode">
      <span className="modeswitch__slider" style={{ transform: `translateX(${index * 100}%)` }} aria-hidden="true" />
      {modes.map((m) => (
        <button
          key={m.id}
          type="button"
          role="tab"
          aria-selected={m.id === mode}
          className={`modeswitch__option${m.id === mode ? " modeswitch__option--on" : ""}`}
          onClick={(e) => {
            // A mouse click mustn't leave the tab focused: Cull's rating keys would then
            // turn on its keyboard-focus mark mid-cull. Tab / Enter keep focus as usual.
            if (e.detail > 0) e.currentTarget.blur();
            onMode(m.id);
          }}
        >
          {m.label}
        </button>
      ))}
    </div>
  );
}
