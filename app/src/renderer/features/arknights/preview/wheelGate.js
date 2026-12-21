// One latch per stage. A drag, a scroll passing over it, and a double click
// (handled by the fullscreen control) must not arm a different preview.
export function bindWheelZoom(element, zoom) {
  let armed = false, start = null;
  function reset() { armed = false; start = null; }
  function down(event) {
    start = event.button === 0 && event.isPrimary !== false ? [event.clientX, event.clientY] : null;
  }
  function move(event) {
    if (start && Math.hypot(event.clientX - start[0], event.clientY - start[1]) > 4) start = null;
  }
  function click(event) {
    move(event);
    if (start && event.detail === 1) armed = !armed;
    start = null;
  }
  function wheel(event) {
    if (armed || event.ctrlKey || document.fullscreenElement?.contains(element)) zoom(event);
  }
  const events = { pointerdown: down, pointermove: move, click, pointerleave: reset, pointercancel: reset, wheel };
  for (const [name, handler] of Object.entries(events)) element.addEventListener(name, handler, { passive: name !== "wheel" });
  window.addEventListener("blur", reset);
  document.addEventListener("fullscreenchange", reset);
  return () => {
    for (const [name, handler] of Object.entries(events)) element.removeEventListener(name, handler);
    window.removeEventListener("blur", reset);
    document.removeEventListener("fullscreenchange", reset);
  };
}
