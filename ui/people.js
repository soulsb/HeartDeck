"use strict";

// Several people at once: their colors, for the window and the big screen.

/** As many as `COLORS` in settings.rs. */
const PEOPLE_COLORS = ["#37a7ff", "#ff9330", "#b26bff", "#2fe0b0", "#ff6fa5", "#ffe04a"];
const personName = (person, i) => person.name || t("people.unnamed").replace("{n}", i + 1);
