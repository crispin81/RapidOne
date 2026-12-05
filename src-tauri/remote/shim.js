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
  // group; double tap: pick it or take the pick off (zoomed in: back out); pinch: zoom in on the full
  // preview to check focus, one finger then moves it. The same sizes and timings as the phone page
  // (RapidCulling plugin/phone/index.html). Each gesture presses Cull's own key (arrows, P), so it
  // does exactly what the key does on the computer.
  var cullTouch = null;
  var cullLastTap = 0;
  var cullZoom = null; // { box, img, path, s, x, y }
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
    return stage.querySelector(":scope > img");
  }
  /** The photo's path, from its preview's address (`/rcthumb/<path>?v=`). */
  function cullPathOf(img) {
    var m = /\/rcthumb\/([^?]*)/.exec(img ? img.getAttribute("src") || "" : "");
    try {
      return m ? decodeURIComponent(m[1]) : null;
    } catch (e) {
      return null;
    }
  }
  function cullUnzoom() {
    if (cullZoom) cullZoom.box.remove();
    cullZoom = null;
  }
  // Zooming in: a copy of the photo over it (the module's own picture is left as it is), sharpened
  // with the full preview as soon as the computer sends it.
  function cullStartZoom(stage) {
    var photo = cullPhoto(stage);
    if (!photo) return null;
    var path = cullPathOf(photo);
    var box = document.createElement("div");
    box.className = "stream-cull-zoom";
    var img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    img.src = photo.currentSrc || photo.src;
    var s = stage.getBoundingClientRect();
    var r = photo.getBoundingClientRect();
    img.style.left = r.left - s.left + "px";
    img.style.top = r.top - s.top + "px";
    img.style.width = r.width + "px";
    img.style.height = r.height + "px";
    box.appendChild(img);
    stage.appendChild(box);
    cullZoom = { box: box, img: img, path: path, s: 1, x: 0, y: 0 };
    if (path) {
      var zoom = cullZoom;
      rpc("plugin:rapidculling|get_full_preview", { path: path }).then(
        function (full) {
          if (cullZoom === zoom && full && full.imageBase64) img.src = full.imageBase64;
        },
        function () {}
      );
    }
    return cullZoom;
  }
  function cullApply() {
    if (cullZoom) cullZoom.img.style.transform = "translate(" + cullZoom.x + "px, " + cullZoom.y + "px) scale(" + cullZoom.s + ")";
  }
  /** Scale `s` about the point (cx, cy) on the screen, as the phone page. */
  function cullZoomAt(s, cx, cy) {
    if (!cullZoom) return;
    var r = cullZoom.box.getBoundingClientRect();
    var px = cx - r.left - parseFloat(cullZoom.img.style.left);
    var py = cy - r.top - parseFloat(cullZoom.img.style.top);
    var ns = Math.min(6, Math.max(1, s));
    cullZoom.x = px - (px - cullZoom.x) * (ns / cullZoom.s);
    cullZoom.y = py - (py - cullZoom.y) * (ns / cullZoom.s);
    cullZoom.s = ns;
    if (ns === 1) {
      cullZoom.x = 0;
      cullZoom.y = 0;
    }
    cullApply();
  }
  document.addEventListener(
    "touchstart",
    function (e) {
      var stage = cullStage(e.target);
      if (!stage) return;
      // The photo changed since (a key, a thumbnail): the zoom was on the last one.
      if (cullZoom && (!cullZoom.box.isConnected || cullZoom.path !== cullPathOf(cullPhoto(stage)))) cullUnzoom();
      var t = e.touches;
      if (t.length === 2) {
        if (!cullZoom) cullStartZoom(stage);
        cullTouch = {
          pinch: Math.hypot(t[0].clientX - t[1].clientX, t[0].clientY - t[1].clientY),
          s: cullZoom ? cullZoom.s : 1,
          cx: (t[0].clientX + t[1].clientX) / 2,
          cy: (t[0].clientY + t[1].clientY) / 2,
        };
      } else if (t.length === 1) {
        cullTouch = { x: t[0].clientX, y: t[0].clientY, zx: cullZoom ? cullZoom.x : 0, zy: cullZoom ? cullZoom.y : 0, time: Date.now() };
      }
    },
    { passive: true }
  );
  document.addEventListener(
    "touchmove",
    function (e) {
      if (!cullTouch || !cullStage(e.target)) return;
      var t = e.touches;
      if (cullTouch.pinch && t.length === 2) {
        e.preventDefault();
        var d = Math.hypot(t[0].clientX - t[1].clientX, t[0].clientY - t[1].clientY);
        cullZoomAt(cullTouch.s * (d / cullTouch.pinch), cullTouch.cx, cullTouch.cy);
      } else if (!cullTouch.pinch && t.length === 1 && cullZoom) {
        e.preventDefault();
        cullZoom.x = cullTouch.zx + (t[0].clientX - cullTouch.x);
        cullZoom.y = cullTouch.zy + (t[0].clientY - cullTouch.y);
        cullApply();
      }
    },
    { passive: false }
  );
  document.addEventListener(
    "touchend",
    function (e) {
      if (!cullTouch || !cullStage(e.target)) return;
      // No mouse events made up from the touch: they'd open the computer's hover magnifier, and a
      // double tap would also be a double-click (a second pick).
      e.preventDefault();
      if (cullTouch.pinch) {
        if (e.touches.length === 0) {
          cullTouch = null;
          // Pinched all the way back out: the module's own photo again.
          if (cullZoom && cullZoom.s === 1) cullUnzoom();
        }
        return;
      }
      var c = e.changedTouches[0];
      var dx = c.clientX - cullTouch.x;
      var dy = c.clientY - cullTouch.y;
      var quick = Date.now() - cullTouch.time < 600;
      if (!cullZoom && quick && Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy) * 1.3) cullKey(dx < 0 ? "ArrowRight" : "ArrowLeft");
      // Swipe up: the next group; down: the one before.
      else if (!cullZoom && quick && Math.abs(dy) > 60 && Math.abs(dy) > Math.abs(dx) * 1.3) cullKey(dy < 0 ? "ArrowDown" : "ArrowUp");
      else if (Math.abs(dx) < 10 && Math.abs(dy) < 10) {
        var now = Date.now();
        if (now - cullLastTap < 300) {
          if (cullZoom) cullUnzoom();
          else cullKey("p");
          cullLastTap = 0;
        } else cullLastTap = now;
      }
      cullTouch = null;
    },
    { passive: false }
  );
  document.addEventListener("touchcancel", function () {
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
  // A key (a laptop's keyboard) moves to another photo: the zoom was on this one.
  window.addEventListener(
    "keydown",
    function () {
      if (cullZoom) cullUnzoom();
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
