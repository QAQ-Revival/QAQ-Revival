# How QAQ-Revival looks

The program is a manager for pictures of characters. The pictures are the colour; everything around them is quiet glass over a soft light in the colours of the current game.

## The window

```
┌──────┬────────────────────────────────────────────────┐
│ mark │ game name · state          jobs  updates  ▶ start │  bar, 60
│ tabs ├──────────┬─────────────────────────┬───────────┤
│      │ list     │ content                 │ details   │  islands, 8 apart
│ games│          │                         │           │
└──────┴──────────┴─────────────────────────┴───────────┘
  76
```

- **Rail**: the pages as icon plus short word, one below the other, the settings last. At its foot the games as icons, one click to switch. The rail and the bar lie directly on the ambient light, without a panel.
- **Islands**: a page is one to three rounded panels with 8 px between them and at the window's edge. A list island is 236 wide, a details island 332, both can be resized by dragging the gap. The content island takes the rest. No panel inside a panel: inside an island, spacing, headings and hairlines group things. Cards are for things with a picture.
- **Bars** at the top of an island hold its title, filters and tools. Content scrolls beneath them and shows through blurred.
- **Glass** floats: menus, dialogs, messages, hints. It blurs what is behind it.
- The page's one main action is filled with the accent and glows a little. Everything else is quiet: a light fill, or nothing until hovered.

## Rules

1. Take every colour, radius, height and text size from `Tokens`, `radius`, `height`, `text`. Spacing is a multiple of 2, usually 4, 6, 8, 10, 12, 16. Never write a colour in a page.
2. Accent marks what is selected, in use, or the main action. Green, amber, red and blue say done, attention, failure, information. Nothing is coloured to decorate.
3. Icons are Lucide outlines at 16 (in controls), 20 (rail) or 12–14 (in badges). A state changes the colour of an icon, never its shape to a filled one. An icon alone always has a tooltip.
4. Text: page titles 20 display semibold, headings 15 semibold, body 13, secondary 12 in `fg2` or `fg3`. Chinese has only regular and bold on Windows, so use semibold for titles and selected names only. Say what a thing is, not how the program works; a line of explanation appears only where the name is not enough.
5. **One row of filters**: the main choice as a segmented control, further filters as one menu at its end. Never two rows of tabs.
6. **Menus show all their entries** and do not scroll, unless there are more than fit in the window.
7. **Dialogs do not scroll.** A question is short. A long list, a form with many fields or a preview is a sheet (from the right, full height) or a page. Questions come one at a time and never while an answer to the last one is still being carried out.
8. A view changes by clicking what names it. A pressed or hovered shape stays inside the shape that is drawn.
9. Pictures: a list row shows the thing itself, small. A click shows it large with zoom, full screen keeps every choice the small view had. A viewer that zooms with the wheel takes the wheel only after a click on it; until then the page scrolls.
10. Lists show everything the game has, with or without a Mod, under the names the game uses. File names are a last resort.
11. Something that takes longer than 150 ms shows that it runs: the control that started it turns, longer work becomes a job in the bar. Content never jumps when data arrives: keep its space with a placeholder.
12. Empty places say in one sentence what would be here, with the action that fills it.
13. Movement lasts 120 to 280 ms, eased out, and only explains a change: a selection glides, a sheet slides, a picture fades in. Nothing moves by itself.
14. The window is at least 1280 × 760 (`MIN_WINDOW` in `crates/ui/src/theme`): the rail, a list, three whole cards, the details and all margins fit. Nothing is made for less; on a smaller screen the window takes the work area. Margins are equal on opposite sides: 8 around and between islands, and the same padding left and right, above the first and below the last item inside one. Both themes, 100 %, 125 % and 150 % scale and long names have to work. Names get an ellipsis and a tooltip.
15. Several Mods on for one thing is 「有冲突」.
16. Everything can be reached with the keyboard: Escape closes, Enter confirms, arrows move in lists, Ctrl+F searches.

## Building with it

`use qaqr_ui::prelude::*;` gives GPUI, `t!`, the tokens and the controls. Read `crates/ui/src` before writing a page; when a control is missing, it belongs there and not into the page. The gallery (`cargo run -p qaqr-ui --example gallery`) shows every control in every state.

A page is an `Entity` that keeps its data, loads it with `task::run`, listens to `Topic`s, and draws from memory: `render` never touches the disk, never sorts or filters a whole library, never allocates per item more than it shows. Lists longer than a screen are virtual. Aim at 120 frames per second while scrolling.

Agents building pages look at them: `bash D:/StudioProjects/QAQR-wt/shot.sh <exe> <out.png> 1440x900 "click 38 200;wait 500"` starts the program hidden with a driver and saves a picture. Set `QAQR_USER_DATA` and `QAQR_DATA_DIR` to a folder with made-up data. Do not photograph the user's own Mod previews.
