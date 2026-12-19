// Pure colour helpers for WCAG 2.x contrast. Colours are { r, g, b, a } with 0-255 channels and 0-1 alpha.

const HEX = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i;
const RGB =
  /^rgba?\(\s*(\d{1,3})\s*[, ]\s*(\d{1,3})\s*[, ]\s*(\d{1,3})\s*(?:[,/]\s*(0|1|0?\.\d+))?\s*\)$/i;

// Accepts #rgb, #rrggbb, rgb() and rgba(); anything else is null.
function parseColor(value) {
  if (typeof value !== "string") return null;
  const text = value.trim();
  const hex = HEX.exec(text);
  if (hex) {
    const digits =
      hex[1].length === 3
        ? [...hex[1]].map((digit) => digit + digit).join("")
        : hex[1];
    return {
      r: parseInt(digits.slice(0, 2), 16),
      g: parseInt(digits.slice(2, 4), 16),
      b: parseInt(digits.slice(4, 6), 16),
      a: 1,
    };
  }
  const rgb = RGB.exec(text);
  if (!rgb) return null;
  const [r, g, b] = rgb.slice(1, 4).map(Number);
  if ([r, g, b].some((channel) => channel > 255)) return null;
  return { r, g, b, a: rgb[4] === undefined ? 1 : Number(rgb[4]) };
}

// Strict #rrggbb form, lowercase. Shorthand is expanded; whitespace and other syntaxes are rejected.
function normalizeHex(value) {
  if (typeof value !== "string" || !HEX.test(value)) return null;
  return toHex(parseColor(value));
}

function toHex({ r, g, b }) {
  return `#${[r, g, b]
    .map((channel) =>
      Math.round(Math.min(255, Math.max(0, channel)))
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
}

function toRgba(color, alpha) {
  return `rgba(${color.r}, ${color.g}, ${color.b}, ${alpha})`;
}

function color(value) {
  const parsed = typeof value === "string" ? parseColor(value) : value;
  if (!parsed) throw new TypeError(`Not a colour: ${value}`);
  return parsed;
}

// Linear interpolation from a towards b; amount 0 is a, 1 is b.
function mix(a, b, amount) {
  const from = color(a);
  const to = color(b);
  return {
    r: Math.round(from.r + (to.r - from.r) * amount),
    g: Math.round(from.g + (to.g - from.g) * amount),
    b: Math.round(from.b + (to.b - from.b) * amount),
    a: 1,
  };
}

// The opaque colour seen when a translucent foreground sits on an opaque background.
function compositeOver(foreground, background) {
  const top = color(foreground);
  const bottom = color(background);
  const alpha = top.a ?? 1;
  return {
    r: top.r * alpha + bottom.r * (1 - alpha),
    g: top.g * alpha + bottom.g * (1 - alpha),
    b: top.b * alpha + bottom.b * (1 - alpha),
    a: 1,
  };
}

function channel(value) {
  const c = value / 255;
  return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function relativeLuminance(value) {
  const { r, g, b } = color(value);
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

// WCAG ratio between 1 and 21. A translucent foreground is composited over the background first.
function contrastRatio(foreground, background) {
  const bottom = color(background);
  const top = compositeOver(foreground, bottom);
  const a = relativeLuminance(top);
  const b = relativeLuminance(bottom);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

export {
  parseColor,
  normalizeHex,
  toHex,
  toRgba,
  mix,
  compositeOver,
  relativeLuminance,
  contrastRatio,
};
