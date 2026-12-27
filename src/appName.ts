/** The build for older processors, RapidOne Legacy (scripts/build-legacy.sh sets the variable). */
export const IS_LEGACY = import.meta.env.VITE_RAPIDONE_LEGACY === "1";
export const APP_NAME = IS_LEGACY ? "RapidOne Legacy" : "RapidOne";
