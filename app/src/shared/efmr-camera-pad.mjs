// efmr-camera.ini uses Xbox positions. The camera's two sticks and its eight buttons
// have separate sets of bindings. The toggle chord can share either button with an action.
export const padDefaults = {
  pad_chord: "l3+r3", pad_move: "left", pad_turn: "right",
  pad_rise: "rt", pad_sink: "lt", pad_roll_left: "lb", pad_roll_right: "rb",
  pad_zoom_in: "up", pad_zoom_out: "down", pad_fast: "l3", pad_reset: "r3",
};
export const padButtons = ["a", "b", "x", "y", "lb", "rb", "lt", "rt", "l3", "r3", "up", "down", "left", "right"];
export const padSticks = ["left", "right"];
const axes = ["pad_move", "pad_turn"];
const actions = Object.keys(padDefaults).filter(field => field !== "pad_chord" && !axes.includes(field));
export const isStick = field => axes.includes(field);

export function validPadValue(field, value) {
  if (typeof value !== "string" || !Object.hasOwn(padDefaults, field)) return false;
  if (field === "pad_chord") {
    const pair = value.split("+");
    return pair.length === 2 && pair[0] !== pair[1] && pair.every(button => padButtons.includes(button));
  }
  return value === "off" || (isStick(field) ? padSticks : padButtons).includes(value);
}

export function validPad(pad) {
  if (!pad || !Object.keys(padDefaults).every(field => validPadValue(field, pad[field]))) return false;
  return [axes, actions].every(group => {
    const used = group.map(field => pad[field]).filter(value => value !== "off");
    return new Set(used).size === used.length;
  });
}

// The editor submits both changes in one call. The writer validates the resulting file again.
export function padChange(pad, field, value) {
  const change = { [field]: value };
  if (field !== "pad_chord" && value !== "off") {
    const group = isStick(field) ? axes : actions;
    const owner = group.find(name => name !== field && pad[name] === value);
    if (owner) change[owner] = pad[field];
  }
  return change;
}
