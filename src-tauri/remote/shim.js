// RapidOne Streaming: stands in for Tauri in a plain browser (remote.rs puts this in front of the
// page, with __RAPIDONE_STREAM_SEED__). The interface's calls go to /rpc on the computer; events
// come back by long polling /events. Our own code (Chris, 27 Nov 2026).
(function () {
  "use strict";
  var seed = window.__RAPIDONE_STREAM_SEED__ || {};
  window.__RAPIDONE_STREAMING__ = true;
  document.documentElement.classList.add("streaming");
  // Touch or mouse and keyboard: bigger controls for a finger or pen, the desktop's own sizes for a
  // laptop. Starts from the device's main pointer, then follows whichever was used last (a laptop
  // with a touch screen switches as it's used).
  var root = document.documentElement;
  function setTouch(on) {
    root.classList.toggle("streaming--touch", on);
  }
  setTouch(matchMedia("(pointer: coarse)").matches);
  window.addEventListener(
    "pointerdown",
    function (e) {
      setTouch(e.pointerType === "touch" || e.pointerType === "pen");
    },
    true
  );

  // Resume opens the folder and photo open on the computer.
  try {
    if (seed.folder) localStorage.setItem("rapidone.lastFolder", seed.folder);
    if (seed.photo) localStorage.setItem("rapidone.lastPhoto", seed.photo);
  } catch (e) {
    /* No storage: Resume just isn't offered. */
  }

  var callbacks = new Map();
  var nextCallback = 1;
  function transformCallback(cb, once) {
    var id = nextCallback++;
    callbacks.set(id, function (data) {
      if (once) callbacks.delete(id);
      return cb ? cb(data) : undefined;
    });
    return id;
  }
  function unregisterCallback(id) {
    callbacks.delete(id);
  }

  function unpaired() {
    // The computer stopped streaming or started again with a new key: ask for the code.
    location.reload();
  }

  function rpc(cmd, args) {
    return fetch("/rpc/" + encodeURIComponent(cmd), {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(args === undefined ? {} : args),
    }).then(
      function (r) {
        if (r.status === 401) {
          unpaired();
          throw "Not connected";
        }
        return r.json().then(function (j) {
          if (!r.ok) throw j && j.error !== undefined ? j.error : r.statusText;
          return j;
        });
      },
      function () {
        throw "Can't reach the computer. Check it's still on the same network.";
      }
    );
  }

  // Events: event name -> (event id -> callback id).
  var listeners = new Map();
  var nextEventId = 1;
  var after = seed.eventSeq || 0;
  var polling = false;
  function deliver(name, payload) {
    var m = listeners.get(name);
    if (!m) return;
    m.forEach(function (handler, eventId) {
      var cb = callbacks.get(handler);
      if (cb) cb({ event: name, id: eventId, payload: payload });
    });
  }
  function poll() {
    if (polling) return;
    polling = true;
    (function next() {
      fetch("/events?after=" + after)
        .then(function (r) {
          if (r.status === 401) {
            unpaired();
            return null;
          }
          return r.json();
        })
        .then(
          function (j) {
            if (!j) return;
            j.events.forEach(function (e) {
              after = Math.max(after, e.seq);
              deliver(e.name, e.payload);
            });
            if (typeof j.next === "number" && j.next < after) after = j.next; // the computer restarted
            next();
          },
          function () {
            setTimeout(next, 2000);
          }
        );
    })();
  }
  poll();

  function windowCall(name) {
    var dpr = window.devicePixelRatio || 1;
    switch (name) {
      case "scale_factor":
        return dpr;
      case "inner_size":
      case "outer_size":
        return { width: Math.round(innerWidth * dpr), height: Math.round(innerHeight * dpr) };
      case "inner_position":
      case "outer_position":
        return { x: 0, y: 0 };
      case "is_maximized":
      case "is_minimized":
      case "is_fullscreen":
      case "is_decorated":
        return false;
      case "is_focused":
        return document.hasFocus();
      case "is_visible":
      case "is_resizable":
        return true;
      case "title":
        return document.title;
      case "theme":
        return "dark";
      default:
        return null;
    }
  }

  function invoke(cmd, args, options) {
    args = args || {};
    var bar = cmd.indexOf("|");
    var plugin = cmd.indexOf("plugin:") === 0 ? cmd.slice(7, bar) : null;
    var name = plugin ? cmd.slice(bar + 1) : cmd;
    if (plugin === "event") {
      if (name === "listen") {
        var eventId = nextEventId++;
        if (!listeners.has(args.event)) listeners.set(args.event, new Map());
        listeners.get(args.event).set(eventId, args.handler);
        rpc("__listen", { event: args.event }).catch(function () {});
        return Promise.resolve(eventId);
      }
      if (name === "unlisten") {
        var m = listeners.get(args.event);
        if (m) m.delete(args.eventId);
        return Promise.resolve(null);
      }
      if (name === "emit" || name === "emit_to") {
        deliver(args.event, args.payload);
        return Promise.resolve(null);
      }
      return Promise.resolve(null);
    }
    if (plugin === "window" || plugin === "webview") return Promise.resolve(windowCall(name));
    if (plugin === "app") {
      if (name === "version") return Promise.resolve(seed.version || "");
      if (name === "name") return Promise.resolve("RapidOne");
      return Promise.resolve(null);
    }
    if (plugin === "dialog") {
      // Choosing a folder opens the one open on the computer; files can't be chosen here.
      if (name === "open" && args.options && args.options.directory) {
        return rpc("current").then(function (c) {
          return c.folder || null;
        });
      }
      return Promise.resolve(null);
    }
    if (plugin === "opener") {
      if (args.url) window.open(args.url, "_blank", "noopener");
      return Promise.resolve(null);
    }
    if (plugin === "rapidculling") {
      // Cull's favourite and recent folders, and its phone page and app, belong to the computer
      // (hidden here): their regular checks get an empty answer rather than an error.
      if (name === "folder_lists") return Promise.resolve({ favourites: [], recent: [] });
      if (name === "phone_app_paired") return Promise.resolve(false);
      if (name === "phone_app_status") return Promise.resolve(null);
      // The magnifier's picture: the photo's own full-size JPEG (remote.rs, /rcfull/), sent as a file
      // rather than base64, instead of the module's 2,400 px (1,920 for a Lumix RW2) full preview.
      if (name === "get_full_preview" && args.path) return cullFullPicture(args.path, cmd, args);
      // The rest go to the computer, which answers only Cull's allowed calls (remote.rs CULL_ALLOWED).
      return rpc(cmd, args);
    }
    if (plugin) return Promise.reject(cmd + " isn't available in RapidOne Streaming");
    return rpc(cmd, args);
  }



  // Full screen (Chris, 27 Nov): once the page has loaded, a small banner says how to fill the
  // screen in this browser (its own keys; nothing to install). Not shown in a web app already on a
  // home screen, or after "Don't show again".
  var standalone = matchMedia("(display-mode: standalone)").matches || matchMedia("(display-mode: fullscreen)").matches || navigator.standalone === true;
  // How to fill the screen in this browser (Chris, 27 Nov: a full-screen hint per browser, no web
  // app install). Keys only where the browser really has one; an iPad's Safari has none.
  function fullScreenSteps() {
    var ua = navigator.userAgent;
    var ios = /iPad|iPhone|iPod/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1);
    if (ios) return "Safari on an iPad has no full screen for web pages: Share, then Add to Home Screen opens it without Safari's bars.";
    if (/Android/.test(ua)) return null;
    if (/Macintosh/.test(ua)) return "Press Control + Command + F (Esc or the same keys to leave).";
    return "Press F11 (F11 again to leave).";
  }
  var dismissed = false;
  try {
    dismissed = localStorage.getItem("rapidone.stream.fullscreenHidden") === "1";
  } catch (e) {
    /* No storage. */
  }
  if (!standalone && !dismissed && fullScreenSteps()) {
    window.addEventListener("load", function () {
      setTimeout(function () {
        var bar = document.createElement("div");
        bar.className = "stream-install";
        bar.setAttribute("role", "status");
        var text = document.createElement("span");
        text.innerHTML = "<b>Full screen:</b> ";
        var steps = document.createElement("span");
        steps.className = "stream-install__steps";
        steps.textContent = fullScreenSteps();
        text.appendChild(steps);
        var never = document.createElement("button");
        never.type = "button";
        never.textContent = "Don't show again";
        never.addEventListener("click", function () {
          try {
            localStorage.setItem("rapidone.stream.fullscreenHidden", "1");
          } catch (e) {
            /* No storage. */
          }
          bar.remove();
        });
        var close = document.createElement("button");
        close.type = "button";
        close.className = "stream-install__close";
        close.textContent = "\u00d7";
        close.title = "Close";
        close.setAttribute("aria-label", "Close");
        close.addEventListener("click", function () {
          bar.remove();
        });
        bar.appendChild(text);
        bar.appendChild(never);
        bar.appendChild(close);
        var style = document.createElement("style");
        style.textContent =
          ".stream-install{position:fixed;left:50%;bottom:16px;transform:translateX(-50%);z-index:2147483647;display:flex;align-items:center;gap:10px;" +
          "max-width:calc(100vw - 32px);box-sizing:border-box;padding:10px 12px 10px 16px;font:13px/1.4 'Exo 2',system-ui,sans-serif;color:#d8d8de;" +
          "background:rgba(16,16,16,.96);border:1px solid rgba(62,230,255,.45);border-radius:8px;box-shadow:0 0 22px rgba(62,230,255,.16)}" +
          ".stream-install b{color:#3ee6ff;font-weight:600}" +
          ".stream-install button{flex:0 0 auto;font:inherit;padding:6px 12px;background:none;color:#d8d8de;border:1px solid rgba(62,230,255,.45);border-radius:5px;cursor:pointer}" +
          ".stream-install button:hover{color:rgb(255,122,26);border-color:rgb(255,122,26)}" +
                    ".stream-install .stream-install__close{border:none;font-size:18px;padding:2px 6px}" +
          ".streaming--touch .stream-install button{padding:10px 14px}";
        document.head.appendChild(style);
        document.body.appendChild(bar);
      }, 1500);
    });
  }

  // ---- Cull on a touch screen: the phone page's gestures on the big photo (Chris, 4 Dec 2026) ----
  // Swipe left / right: the next / previous shot in the group; swipe up / down: the next / previous
  // group; double tap: pick it or take the pick off. The same sizes and timings as the phone page
  // (RapidCulling plugin/phone/index.html). Each gesture presses Cull's own key (arrows, P), so it
  // does exactly what the key does on the computer.
  // Checking focus (Chris, 5 Dec): touch and hold, then drag, and the finger is the mouse for Cull's
  // own magnifier; lift to close it. No pinch zoom: one way to look closer, less to go wrong.
  var cullTouch = null;
  var cullLastTap = 0;
  function cullKey(key) {
    var code = key.length === 1 ? "Key" + key.toUpperCase() : key;
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: key, code: code, bubbles: true, cancelable: true }));
    document.body.dispatchEvent(new KeyboardEvent("keyup", { key: key, code: code, bubbles: true, cancelable: true }));
  }
  function cullStage(target) {
    var el = target && target.closest ? target.closest(".loupe__main") : null;
    return el && el.closest(".rapidculling") ? el : null;
  }
  function cullPhoto(stage) {
    return stage ? stage.querySelector(":scope > img") : null;
  }
  /** The magnifier's picture: the photo's own full-size JPEG (remote.rs, /rcfull/), as a file. */
  function cullFullPicture(path, cmd, args) {
    return new Promise(function (resolve) {
      var img = new Image();
      img.onload = function () {
        resolve({ path: path, imageBase64: img.src, width: img.naturalWidth, height: img.naturalHeight });
      };
      img.onerror = function () {
        resolve(rpc(cmd, args));
      };
      img.src = "/rcfull/" + encodeURIComponent(path);
    });
  }
  // The module opens its magnifier from the mouse (enter, move, leave on its photo), so the finger
  // is passed on as those. A quick swipe moves before the hold, so it still changes photo.
  var CULL_HOLD_MS = 250;
  var cullMag = null; // { img, timer, on, x, y }
  function cullMouse(type, img, x, y) {
    img.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, view: window }));
  }
  function cullMagEnd() {
    if (!cullMag) return;
    clearTimeout(cullMag.timer);
    if (cullMag.on) cullMouse("mouseout", cullMag.img, 0, 0);
    cullMag = null;
  }
  document.addEventListener(
    "touchstart",
    function (e) {
      var stage = cullStage(e.target);
      if (!stage) return;
      var t = e.touches;
      cullMagEnd();
      if (t.length !== 1) {
        cullTouch = null;
        return;
      }
      cullTouch = { x: t[0].clientX, y: t[0].clientY, time: Date.now() };
      var photo = cullPhoto(stage);
      if (!photo) return;
      var mag = (cullMag = { img: photo, on: false, x: t[0].clientX, y: t[0].clientY });
      mag.timer = setTimeout(function () {
        if (cullMag !== mag || !mag.img.isConnected) return;
        mag.on = true;
        cullMouse("mouseover", mag.img, mag.x, mag.y);
        cullMouse("mousemove", mag.img, mag.x, mag.y);
      }, CULL_HOLD_MS);
    },
    { passive: true }
  );
  document.addEventListener(
    "touchmove",
    function (e) {
      if (!cullTouch || !cullMag || !cullStage(e.target)) return;
      var t = e.touches;
      if (t.length !== 1) return;
      cullMag.x = t[0].clientX;
      cullMag.y = t[0].clientY;
      if (cullMag.on) {
        e.preventDefault();
        cullMouse("mousemove", cullMag.img, cullMag.x, cullMag.y);
      } else if (Math.abs(cullMag.x - cullTouch.x) > 10 || Math.abs(cullMag.y - cullTouch.y) > 10) {
        // Moved before the hold: a swipe, not the magnifier.
        cullMagEnd();
      }
    },
    { passive: false }
  );
  document.addEventListener(
    "touchend",
    function (e) {
      if (!cullTouch || !cullStage(e.target)) return;
      // No mouse events made up from the touch: they'd open the computer's hover magnifier and leave
      // it open (5 Dec), and a double tap would also be a double-click (a second pick).
      e.preventDefault();
      var held = cullMag && cullMag.on;
      cullMagEnd();
      // Whatever the gesture, no magnifier left open by a made-up mouse event that got through.
      var shown = cullPhoto(cullStage(e.target));
      if (shown) cullMouse("mouseout", shown, 0, 0);
      var start = cullTouch;
      cullTouch = null;
      if (held) {
        cullLastTap = 0;
        return;
      }
      var c = e.changedTouches[0];
      var dx = c.clientX - start.x;
      var dy = c.clientY - start.y;
      var quick = Date.now() - start.time < 600;
      if (quick && Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy) * 1.3) cullKey(dx < 0 ? "ArrowRight" : "ArrowLeft");
      // Swipe up: the next group; down: the one before.
      else if (quick && Math.abs(dy) > 60 && Math.abs(dy) > Math.abs(dx) * 1.3) cullKey(dy < 0 ? "ArrowDown" : "ArrowUp");
      else if (Math.abs(dx) < 10 && Math.abs(dy) < 10) {
        var now = Date.now();
        if (now - cullLastTap < 300) {
          cullKey("p");
          cullLastTap = 0;
        } else cullLastTap = now;
      }
    },
    { passive: false }
  );
  document.addEventListener("touchcancel", function () {
    cullMagEnd();
    cullTouch = null;
  });
  // A long press on the photo is the right-click (Cull: the next photo) on some tablets: not by touch.
  var lastPointer = "mouse";
  window.addEventListener(
    "pointerdown",
    function (e) {
      lastPointer = e.pointerType;
    },
    true
  );
  window.addEventListener(
    "contextmenu",
    function (e) {
      if ((lastPointer === "touch" || lastPointer === "pen") && cullStage(e.target)) {
        e.preventDefault();
        e.stopPropagation();
      }
    },
    true
  );

  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: function (event, eventId) {
      var m = listeners.get(event);
      if (m) m.delete(eventId);
    },
  };
  window.__TAURI_INTERNALS__ = {
    invoke: invoke,
    transformCallback: transformCallback,
    unregisterCallback: unregisterCallback,
    convertFileSrc: function (path, protocol) {
      // Cull's previews: fetched from the computer (remote.rs serve_thumb).
      if (protocol === "rcthumb") return "/rcthumb/" + encodeURIComponent(path);
      return path;
    },
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { windowLabel: "main", label: "main" },
    },
    plugins: {},
  };
})();
