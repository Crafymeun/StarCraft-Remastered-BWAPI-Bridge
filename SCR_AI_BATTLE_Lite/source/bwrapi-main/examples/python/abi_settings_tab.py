"""Adds a tab to the game's settings screen and takes its checkbox from there: python abi_settings_tab.py <game pid> [seconds]

The program serves a tab script on 127.0.0.1 and has the game put a `<script>` for it into the settings page
(`OptionsPanel`) with `bwr_panel_html_set`. The script adds an "Example" tab at the top of the tab list, with a checkbox
whose value it posts back here. Open the settings screen (main menu, or F10 then Options in a match) after the program
started: a screen already open keeps what it had. It runs for <seconds> (default 120); closing the session takes the
tab off the next time the screen opens. The game must run the in-game DLL of this build (`Session.attach` puts it in).
"""

import http.server
import json
import sys
import threading
import time

from bwrapi import native

abi = native.abi

TAB_SCRIPT = r"""
(function () {
  if (window.exampleTab) return;
  var base = document.currentScript.src.replace(/\/tab\.js.*$/, "");
  var locale = (/[?&]locale=([^&]*)/.exec(location.search) || [])[1] || "";
  var tab, pane, nav, shown, on = false;
  var style = document.createElement("style");
  style.textContent =
    ".Tab-nav>.Tab-label,.Tab-nav>.Tab-nav-fill{order:2}#example-tab{order:1}" +
    "body.example-on .Tabs>section.Tab:not(#example-pane),#example-pane{display:none}" +
    "body.example-on #example-pane{display:block;flex-grow:1}" +
    "#example-pane>div{position:relative;z-index:1;padding:24px;color:#fff;font-size:18px}";
  document.head.appendChild(style);

  function show(value) {
    if (value === on) return;
    on = value;
    if (on) shown = nav.querySelector(".Tab-label.active");
    if (shown) shown.classList.toggle("active", !on);
    document.body.classList.toggle("example-on", on);
    tab.classList.toggle("active", on);
  }

  function build() {
    tab = document.createElement("label");
    tab.id = "example-tab";
    tab.className = "Tab-label";
    tab.textContent = "Example";
    tab.addEventListener("click", function () { show(true); });
    pane = document.createElement("section");
    pane.id = "example-pane";
    pane.className = "Tab active";
    pane.innerHTML = '<div><label><input type="checkbox" id="example-enabled"> Enabled</label></div>';
    var box = pane.querySelector("#example-enabled");
    box.addEventListener("change", function () {
      fetch(base + "/state", { method: "POST", body: JSON.stringify({ enabled: box.checked }) });
    });
    fetch(base + "/state?locale=" + locale).then(function (r) { return r.json(); }).then(function (state) { box.checked = state.enabled; });
  }

  function attach() {
    var tabs = document.querySelector(".Tabs");
    nav = tabs && tabs.querySelector("nav.Tab-nav");
    if (!nav) return;
    if (!tab) build();
    if (tab.parentNode !== nav) nav.appendChild(tab);
    if (pane.parentNode !== tabs) tabs.appendChild(pane);
  }

  document.addEventListener("click", function (event) {
    var label = on && event.target.closest && event.target.closest(".Tab-label");
    if (label && label !== tab) show(false);
  }, true);
  new MutationObserver(attach).observe(document.documentElement, { childList: true, subtree: true });
  attach();
  window.exampleTab = true;
})();
"""

state = {"enabled": False}


class Server(http.server.BaseHTTPRequestHandler):
    def reply(self, body: bytes, kind: str) -> None:
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Access-Control-Allow-Origin", "*")  # the page's origin is the game's own server
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path.startswith("/tab.js"):
            self.reply(TAB_SCRIPT.encode(), "text/javascript")
        elif self.path.startswith("/state"):
            print(f"the settings screen opened ({self.path.partition('?')[2]})", flush=True)
            self.reply(json.dumps(state).encode(), "application/json")
        else:
            self.send_error(404)

    def do_POST(self):
        state.update(json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}"))
        print(f"enabled: {state['enabled']}", flush=True)
        self.reply(b"{}", "application/json")

    def log_message(self, *args):
        pass


if len(sys.argv) not in (2, 3):
    sys.exit("usage: python abi_settings_tab.py <PID> [seconds]")
seconds = float(sys.argv[2]) if len(sys.argv) > 2 else 120.0
server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
threading.Thread(target=server.serve_forever, daemon=True).start()
with native.Session.attach(int(sys.argv[1])) as session:
    if not session.capabilities() & abi.CAP_PANEL_HTML:
        sys.exit("the game runs no in-game DLL of this build that adds HTML to its web panels")
    session.panel_html_set("OptionsPanel", f'<script async src="http://127.0.0.1:{server.server_port}/tab.js"></script>')
    print("open the game's settings screen", flush=True)
    time.sleep(seconds)
server.shutdown()
