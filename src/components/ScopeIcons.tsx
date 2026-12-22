import { useId } from "react";

/**
 * Smart scope setup icons for astro Stack (Chris, 17 Dec): our own outline drawings of a Seestar
 * (S30 Pro: tilted tube on a column, tripod) and a DwarfLab Draco (tall column, round lens arm,
 * base), no brand logos. 24x24, thin lines in currentColor, transparent background.
 */
const svgProps = {
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 0.74,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
  "aria-hidden": true,
};

export function SeestarIcon({ size = 80 }: { size?: number }) {
  // The tube sits in front of the column: a mask hides the column's lines behind it.
  const cut = useId().replace(/:/g, "");
  const tube = "translate(14.4 8.2) rotate(38)";
  return (
    <svg width={size} height={size} {...svgProps}>
      <defs>
        <mask id={cut} maskUnits="userSpaceOnUse" x={0} y={0} width={24} height={24}>
          <rect width={24} height={24} fill="#fff" />
          <path transform={tube} d="M-5.4 -3.3H3A3.3 3.3 0 0 1 3 3.3H-5.4Z" fill="#000" stroke="#000" />
        </mask>
      </defs>
      <path mask={`url(#${cut})`} d="M5.5 16.8V8.8a2.8 2.8 0 0 1 5.6 0V13.6H17V16.8a1.2 1.2 0 0 1-1.2 1.2H6.7a1.2 1.2 0 0 1-1.2-1.2Z" />
      <g transform={tube}>
        <path d="M-5.4 -2.5H3A2.5 2.5 0 0 1 3 2.5H-5.4Z" />
        <path d="M-3.5 -2.5V2.5" />
      </g>
      <path d="M11.2 18v1.5M11.2 19.5 6.5 21.8M11.2 19.5 15.9 21.8M11.2 19.5V22.2" />
    </svg>
  );
}

export function DwarfLabIcon({ size = 80 }: { size?: number }) {
  return (
    <svg width={size} height={size} {...svgProps}>
      <path d="M6.5 18.6V5.6a2.8 2.8 0 0 1 5.6 0V14.8H15.4a2.4 2.4 0 0 1 2.4 2.4V18.6Z" />
      <path d="M6.5 7h2.4" />
      <path d="M12.1 4.5H17.6M12.1 13.2 14.7 11.5" />
      <circle cx={17.6} cy={8.6} r={4.1} />
      <circle cx={17.6} cy={8.6} r={1.9} />
      <path d="M7.6 20.8h9.2" />
    </svg>
  );
}
