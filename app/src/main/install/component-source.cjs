"use strict";

// Bundled and cached packages may still carry the same repository under the former organization.
function matchesSource(source, expected) {
  return source === expected || (expected.startsWith("https://github.com/Mira-Tools/")
    && source === expected.replace("https://github.com/Mira-Tools/", "https://github.com/QAQ-Revival/"));
}
module.exports = { matchesSource };
