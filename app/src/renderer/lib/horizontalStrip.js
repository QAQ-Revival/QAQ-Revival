// Bind only the strip, so a wheel over the page still uses native scrolling.
// A React ref can attach more than once; the listener identities stay the same.
export function horizontalStrip(node, { wheel = true } = {}) {
  if (!node) return;
  if (wheel) node.addEventListener("wheel", scrollStrip, { passive: false });
  node.addEventListener("pointerdown", startDrag);
}

function scrollStrip(event) {
  const node = event.currentTarget;
  if (event.ctrlKey || event.defaultPrevented || !event.deltaY || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
  if (node.scrollWidth <= node.clientWidth) return;
  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? node.clientWidth : 1;
  event.preventDefault();
  node.scrollLeft += event.deltaY * unit;
}

function startDrag(event) {
  const node = event.currentTarget;
  if (event.button !== 0 || event.pointerType !== "mouse" || node.scrollWidth <= node.clientWidth) return;
  const { pointerId, clientX } = event;
  const zoom = node.currentCSSZoom || 1;
  const left = node.scrollLeft;
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  let dragging = false;

  function move(e) {
    if (e.pointerId !== pointerId) return;
    const dx = e.clientX - clientX;
    if (!dragging) {
      if (Math.abs(dx) < 5 || !node.isConnected) return;
      dragging = true;
      // Capture only after crossing the threshold. A tap still goes to the
      // exact button under the mouse; a release after dragging goes to the strip.
      node.setPointerCapture(pointerId);
      node.dataset.scrolling = "true";
    }
    node.scrollLeft = left - dx / zoom;
  }
  function finish(e) {
    if (e.pointerId != null && e.pointerId !== pointerId) return;
    controller.abort();
    delete node.dataset.scrolling;
  }
  window.addEventListener("pointermove", move, options);
  window.addEventListener("pointerup", finish, options);
  window.addEventListener("pointercancel", finish, options);
  window.addEventListener("blur", finish, { signal: controller.signal });
}
