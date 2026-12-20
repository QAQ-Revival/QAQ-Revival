// A wheel turned over a picture zooms it only when the pointer was put there on purpose: the
// last place the pointer was moved to has to be inside the picture. A page scrolled from its
// title carries pictures under a resting pointer; they must not take the wheel over half way,
// and the rest of that turn of the wheel keeps scrolling the page too.
const QUIET = 250;
const HOVER = 500;
let place = null;
let turned = -Infinity;
let zooming = null;

window.addEventListener("pointermove", event => {
  // Content that scrolls under a resting pointer reports a move at the same place.
  if (place && place.x === event.clientX && place.y === event.clientY) return;
  place = { x: event.clientX, y: event.clientY, target: event.target, since: event.timeStamp };
  zooming = null;
}, { capture: true, passive: true });

function resetHover() {
  place = null;
  zooming = null;
}
window.addEventListener("blur", resetHover);
document.addEventListener("pointerleave", resetHover);
document.addEventListener("fullscreenchange", resetHover);

// Whether this wheel event zooms `element`. Decided when a turn of the wheel begins and kept
// until the wheel has rested.
export function wheelZooms(event, element) {
  const fresh = event.timeStamp - turned > QUIET;
  turned = event.timeStamp;
  // A pinch, and a picture that fills the screen, have nothing else to move.
  if (event.ctrlKey || document.fullscreenElement?.contains(element)) return true;
  // A continuous page scroll never starts zooming halfway through the gesture.
  // Movement inside the same preview restarts the dwell time as well.
  if (fresh) zooming = place && event.timeStamp - place.since >= HOVER &&
    element.contains(place.target) ? element : null;
  return zooming === element;
}
