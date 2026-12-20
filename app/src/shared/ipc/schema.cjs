"use strict";

// No mapper sends zero arguments. A mapper sends one value (including
// undefined or an array). The few two-argument protocols opt in with pair().
const pass = value => value;
const pair = map => ({ pair: map });

function endpoint(name, mapper) {
  if (!mapper) return { name, count: 0, args: () => [] };
  if (mapper.pair) return { name, count: 2, args: mapper.pair };
  return { name, count: 1, args: (...input) => [mapper(...input)] };
}
const main = (name, channel, map) => ({ channel, main: endpoint(name, map) });
const overlay = (name, channel, map) => ({ channel, overlay: endpoint(name, map) });
const both = (name, channel, map, overlayName = name, overlayMap = map) => ({
  channel, main: endpoint(name, map), overlay: endpoint(overlayName, overlayMap)
});

// The payload mapper never sees the Electron event. It can return null to
// ignore a message, e.g. one belonging to another publishing task.
function push(name, channel, scope = "main", receive = value => [value]) {
  if (!["main", "overlay", "both"].includes(scope)) throw Error("Invalid event scope: " + channel);
  return {
    channel, receive, count: receive.length === 0 ? 0 : 1,
    ...(scope !== "overlay" && { main: { name } }),
    ...(scope !== "main" && { overlay: { name } })
  };
}

module.exports = { main, overlay, both, pass, pair, push };
