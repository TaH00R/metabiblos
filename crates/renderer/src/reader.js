(function () {
  "use strict";
  var $ = function (id) { return document.getElementById(id); };
  var body = document.body;
  var root = document.documentElement;
  var key = "metabiblos:" + body.getAttribute("data-book") + ":";
  // Storage is unavailable in sandboxed previews and some private modes; reading works without it.
  function get(name) { try { return localStorage.getItem(key + name); } catch (e) { return null; } }
  function set(name, value) { try { localStorage.setItem(key + name, value); } catch (e) { /* optional */ } }

  // Panels
  var names = ["toc", "search", "settings"];
  function isOpen(name) {
    return name === "toc" ? body.classList.contains("toc-open") : !$(name).hidden;
  }
  function show(name, open, refocus) {
    if (name === "toc") body.classList.toggle("toc-open", open);
    else $(name).hidden = !open;
    $(name + "-toggle").setAttribute("aria-expanded", String(open));
    if (!open && refocus) $(name + "-toggle").focus();
  }
  function toggle(name) {
    var open = !isOpen(name);
    names.forEach(function (n) { if (n !== name && isOpen(n)) show(n, false); });
    show(name, open, true);
    if (!open) return;
    if (name === "search") $("q").focus();
    else if (name === "settings") $("settings").querySelector("button").focus();
    else {
      var link = $("toc").querySelector("[aria-current]") || $("toc").querySelector("a");
      if (link) link.focus();
    }
  }
  names.forEach(function (n) { $(n + "-toggle").addEventListener("click", function () { toggle(n); }); });
  $("toc").addEventListener("click", function (e) { if (e.target.closest("a")) show("toc", false); });
  document.addEventListener("click", function (e) {
    names.forEach(function (n) {
      if (isOpen(n) && !$(n).contains(e.target) && !$(n + "-toggle").contains(e.target)) show(n, false);
    });
  });
  document.addEventListener("keydown", function (e) {
    if (e.key === "Escape") {
      names.forEach(function (n) { if (isOpen(n)) show(n, false, true); });
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName)) return;
    if (e.key === "/") { e.preventDefault(); if (!isOpen("search")) toggle("search"); }
    else if (e.key === "t") {
      e.preventDefault();
      if (getComputedStyle($("toc-toggle")).display === "none") $("toc").querySelector("a").focus();
      else toggle("toc");
    }
  });

  // Text settings
  var size = Number(get("size")) || 0;
  var leading = Number(get("leading")) || 0;
  function apply() {
    size = Math.max(-3, Math.min(8, size));
    leading = Math.max(-3, Math.min(6, leading));
    root.style.setProperty("--zoom", String(1 + size * 0.1));
    root.style.setProperty("--lead-add", String(leading * 0.1));
    set("size", size);
    set("leading", leading);
  }
  $("settings").addEventListener("click", function (e) {
    var b = e.target.closest("button");
    if (!b) return;
    if (b.hasAttribute("data-reset")) { size = 0; leading = 0; }
    size += Number(b.getAttribute("data-size")) || 0;
    leading += Number(b.getAttribute("data-leading")) || 0;
    apply();
  });
  if (size || leading) apply();

  // Search
  function fold(s) {
    return s.normalize("NFKD").replace(/[\u0300-\u036f]/g, "").toLowerCase();
  }
  var entries = null;
  function load() {
    if (entries) return entries;
    entries = [];
    if (window.MBB_INDEX) {
      window.MBB_INDEX.forEach(function (c) {
        entries.push({ chapter: c[0], href: c[1], text: c[0], fold: fold(c[0]), title: true });
        c[2].forEach(function (b) {
          entries.push({ chapter: c[0], href: c[1] + "#" + b[0], text: b[1], fold: fold(b[1]) });
        });
      });
      return entries;
    }
    document.querySelectorAll(".chapter").forEach(function (section) {
      var title = section.querySelector(".chapter-title").textContent;
      entries.push({ chapter: title, href: "#" + section.id, text: title, fold: fold(title), title: true });
      section.querySelectorAll("p[id],h2[id],h3[id],h4[id],h5[id],h6[id],pre[id],figure[id],.table[id],.equation[id]")
        .forEach(function (el) {
          if (el.classList.contains("chapter-title")) return;
          var text = el.classList.contains("table")
            ? Array.prototype.map.call(el.querySelectorAll("caption,th,td"), function (c) { return c.textContent; }).join(" ")
            : el.textContent;
          var img = el.querySelector("img");
          if (img && img.alt) text = img.alt + " " + text;
          if (text.trim()) entries.push({ chapter: title, href: "#" + el.id, text: text, fold: fold(text) });
        });
    });
    return entries;
  }
  function boundary(text, at) { return at === 0 || !/[\p{L}\p{N}]/u.test(text.charAt(at - 1)); }
  function search(query) {
    var words = fold(query).split(/\s+/).filter(Boolean);
    var phrase = words.join(" ");
    var hits = [];
    if (!words.length) return hits;
    load().forEach(function (entry, order) {
      var score = entry.title ? 4 : 0;
      for (var i = 0; i < words.length; i++) {
        var at = entry.fold.indexOf(words[i]);
        if (at < 0) return;
        score += boundary(entry.fold, at) ? 3 : 1;
      }
      if (words.length > 1 && entry.fold.indexOf(phrase) >= 0) score += 5;
      hits.push({ entry: entry, score: score, order: order });
    });
    return hits.sort(function (a, b) { return b.score - a.score || a.order - b.order; });
  }
  function snippet(target, entry, words) {
    // Folding can change string length, so locate the word in the original by folding prefixes.
    var chars = Array.from(entry.text);
    var starts = [];
    var folded = "";
    chars.forEach(function (c) { starts.push(folded.length); folded += fold(c); });
    var spans = [];
    words.forEach(function (w) {
      var at = folded.indexOf(w);
      if (at < 0) return;
      var a = 0;
      while (a + 1 < starts.length && starts[a + 1] <= at) a++;
      var b = a;
      while (b < starts.length && starts[b] < at + w.length) b++;
      spans.push([a, b]);
    });
    spans.sort(function (a, b) { return a[0] - b[0]; });
    var from = Math.max(0, (spans.length ? spans[0][0] : 0) - 40);
    var to = Math.min(chars.length, from + 160);
    var pos = from;
    if (from) target.append("…");
    spans.forEach(function (s) {
      if (s[0] < pos || s[1] > to) return;
      target.append(chars.slice(pos, s[0]).join(""));
      var m = document.createElement("mark");
      m.textContent = chars.slice(s[0], s[1]).join("");
      target.append(m);
      pos = s[1];
    });
    target.append(chars.slice(pos, to).join("") + (to < chars.length ? "…" : ""));
  }
  var timer;
  $("q").addEventListener("input", function () {
    clearTimeout(timer);
    timer = setTimeout(function () {
      var query = $("q").value;
      var hits = search(query);
      var words = fold(query).split(/\s+/).filter(Boolean);
      var list = $("results");
      list.textContent = "";
      hits.slice(0, 50).forEach(function (hit) {
        var li = document.createElement("li");
        var a = document.createElement("a");
        a.href = hit.entry.href;
        var where = document.createElement("small");
        where.textContent = hit.entry.chapter;
        a.append(where);
        snippet(a, hit.entry, words);
        li.append(a);
        list.append(li);
      });
      $("search-status").textContent = !words.length ? "" : !hits.length ? "No matches."
        : hits.length > 50 ? hits.length + " matches, showing the first 50."
        : hits.length + (hits.length === 1 ? " match." : " matches.");
    }, 80);
  });
  $("results").addEventListener("click", function (e) { if (e.target.closest("a")) show("search", false); });

  // Highlight the place a link or search result points to.
  function mark() {
    document.querySelectorAll(".found").forEach(function (el) { el.classList.remove("found"); });
    var id = location.hash.slice(1);
    var el = id && $(id);
    if (el && el.matches("p,pre,figure,.table,.footnote,.equation")) el.classList.add("found");
  }
  window.addEventListener("hashchange", mark);
  mark();

  // Reading position
  var spot = "scroll:" + location.pathname.split("/").pop();
  if (!location.hash) {
    var saved = Number(get(spot));
    if (saved > 0) window.scrollTo(0, saved * root.scrollHeight);
  }
  var pending;
  window.addEventListener("scroll", function () {
    clearTimeout(pending);
    pending = setTimeout(function () { set(spot, (window.scrollY / root.scrollHeight).toFixed(5)); }, 300);
  }, { passive: true });
})();
