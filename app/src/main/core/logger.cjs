"use strict";

const electron = require("electron");
const path = require("path");
const LOGS_DIR = path.join(electron.app.getPath("userData"), "logs");
const history = require("./history.cjs").createHistory(LOGS_DIR);
function formatMessage(level, message, ...args) {
  const timestamp = new Date().toISOString().replace("T", " ").slice(0, -1);
  let formattedArgs = args.map(arg => {
    if (arg instanceof Error) return arg.stack || arg.message;
    if (typeof arg === "object") return JSON.stringify(arg);
    return String(arg);
  }).join(" ");
  if (formattedArgs) {
    return `[${timestamp}] [${level}] ${message} ${formattedArgs}`;
  }
  return `[${timestamp}] [${level}] ${message}`;
}
function writeToFile(text) {
  history.append(text);
}
const logger = {
  // Operation details (including local archive passwords) stay in the user's
  // journal. They must not get mirrored to the console or renderer events.
  event(area, title, detail = "", level = "INFO") {
    try {
      const body = typeof detail === "string" ? detail : JSON.stringify(detail, null, 2);
      writeToFile(formatMessage(level, `[${area}] ${String(title).replace(/[\r\n]+/g, " ")}` + (body ? "\n" + body : "")));
    } catch (error) {
      console.error("Operation log:", error.message);
    }
  },
  info(message, ...args) {
    const text = formatMessage("INFO", message, ...args);
    console.log(text);
    writeToFile(text);
  },
  error(message, ...args) {
    const text = formatMessage("ERROR", message, ...args);
    console.error(text);
    writeToFile(text);
  },
  warn(message, ...args) {
    const text = formatMessage("WARN", message, ...args);
    console.warn(text);
    writeToFile(text);
  },
  getLogsPath() {
    return LOGS_DIR;
  }
};
function initialize() {
  try {
    history.initialize();
    const app = electron.app;
    logger.event("system", "QAQR " + app.getVersion?.(), { platform: process.platform, arch: process.arch, electron: process.versions.electron });
    app.on?.("render-process-gone", (_e, _contents, details) => logger.event("system", "render-process-gone", details, "ERROR"));
    app.on?.("child-process-gone", (_e, details) => logger.event("system", "child-process-gone", details, "ERROR"));
    app.on?.("web-contents-created", (_e, contents) => {
      contents.on("console-message", event => {
        if (!["warning", "error"].includes(event.level) || !contents.getURL().startsWith("file:")) return;
        logger.event("system", String(event.message).slice(0, 320), {
          message: String(event.message).slice(0, 8192),
          source: event.sourceId?.split("?")[0], line: event.lineNumber,
        }, event.level === "error" ? "ERROR" : "WARN");
      });
    });
    app.on?.("before-quit", () => { void history.flush(); });
  } catch (error) {
    console.error("[Logger] Cannot open logs", error.message);
  }
}
module.exports = {
  initialize,
  history,
  logger
};
