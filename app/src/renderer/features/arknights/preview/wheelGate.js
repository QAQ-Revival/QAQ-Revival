// A wheel turned over a picture zooms it only when the pointer was put there on purpose: the
// last place the pointer was moved to has to be inside the picture. A page scrolled from its
// title carries pictures under a resting pointer; they must not take the wheel over half way,
// and the rest of that turn of the wheel keeps scrolling the page too.
const QUIET = 250;
let place = null;
let entered = null;
let turned = -Infinity;
let zooming = null;

window.addEventListener("pointermove", event => {
  // Content that scrolls under a resting pointer reports a move at the same place.
  if (place && place.x === event.clientX && place.y === event.clientY) return;
  place = { x: event.clientX, y: event.clientY };
  entered = event.target;
}, { capture: true, passive: true });

// Whether this wheel event zooms `element`. Decided when a turn of the wheel begins and kept
// until the wheel has rested.
export function wheelZooms(event, element) {
  const fresh = event.timeStamp - turned > QUIET;
  turned = event.timeStamp;
  // A pinch, and a picture that fills the screen, have nothing else to move.
  if (event.ctrlKey || document.fullscreenElement?.contains(element)) return true;
  if (fresh) zooming = entered instanceof Node && element.contains(entered) ? element : null;
  return zooming === element;
}
