import test from "node:test";
import assert from "node:assert/strict";

import {
  MOBILE_MENU_DESKTOP_MIN_WIDTH,
  MOBILE_MENU_DESKTOP_QUERY,
  createMobileMenu,
  isMobileMenuDesktopWidth,
} from "./src/scripts/mobileMenu.ts";

class FakeClassList {
  constructor(initial = []) {
    this.names = new Set(initial);
  }

  toggle(name, force) {
    if (force === undefined) {
      if (this.names.has(name)) {
        this.names.delete(name);
        return false;
      }
      this.names.add(name);
      return true;
    }
    if (force) this.names.add(name);
    else this.names.delete(name);
    return Boolean(force);
  }

  contains(name) {
    return this.names.has(name);
  }
}

class FakeElement {
  constructor(ownerDocument, name, classes = []) {
    this.ownerDocument = ownerDocument;
    this.name = name;
    this.classList = new FakeClassList(classes);
    this.attributes = new Map();
    this.listeners = new Map();
    this.parent = null;
    this.children = [];
  }

  append(child) {
    child.parent = this;
    this.children.push(child);
    return child;
  }

  contains(node) {
    for (let cur = node; cur; cur = cur.parent) {
      if (cur === this) return true;
    }
    return false;
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }

  getAttribute(name) {
    return this.attributes.get(name) ?? null;
  }

  addEventListener(type, listener) {
    if (!this.listeners.has(type)) this.listeners.set(type, []);
    this.listeners.get(type).push(listener);
  }

  focus() {
    this.ownerDocument.activeElement = this;
  }

  dispatchEvent(event) {
    for (const listener of this.listeners.get(event.type) ?? []) listener(event);
    if (event.bubbles !== false && this.parent) this.parent.dispatchEvent(event);
    return true;
  }

  click() {
    this.dispatchEvent({ type: "click", target: this, bubbles: true });
  }
}

class FakeMediaQueryList {
  constructor(query, matches) {
    this.query = query;
    this.matches = matches;
    this.listeners = [];
  }

  addEventListener(type, listener) {
    if (type === "change") this.listeners.push(listener);
  }

  setMatches(matches) {
    if (this.matches === matches) return;
    this.matches = matches;
    for (const listener of this.listeners) listener({ type: "change", matches, media: this.query });
  }
}

function queryMatches(query, width) {
  const minWidth = query.match(/^\(min-width:\s*(\d+)px\)$/);
  return minWidth ? width >= Number(minWidth[1]) : false;
}

class FakeWindow {
  constructor(width) {
    this.innerWidth = width;
    this.mediaQueries = new Map();
    this.resizeListeners = [];
  }

  matchMedia(query) {
    if (!this.mediaQueries.has(query)) {
      this.mediaQueries.set(query, new FakeMediaQueryList(query, queryMatches(query, this.innerWidth)));
    }
    return this.mediaQueries.get(query);
  }

  addEventListener(type, listener) {
    if (type === "resize") this.resizeListeners.push(listener);
  }

  setViewport(width) {
    this.innerWidth = width;
    for (const mql of this.mediaQueries.values()) mql.setMatches(queryMatches(mql.query, width));
    for (const listener of this.resizeListeners) listener({ type: "resize" });
  }
}

function setup({ width = 390, withMatchMedia = true } = {}) {
  const doc = new FakeElement(null, "#document");
  doc.activeElement = null;
  const toggle = doc.append(new FakeElement(doc, "mobile-menu-toggle"));
  toggle.setAttribute("aria-expanded", "false");
  const nav = doc.append(new FakeElement(doc, "mobile-nav", ["hidden"]));
  const iconOpen = toggle.append(new FakeElement(doc, "mobile-menu-icon-open"));
  const iconClose = toggle.append(new FakeElement(doc, "mobile-menu-icon-close", ["hidden"]));
  const link1 = nav.append(new FakeElement(doc, "link-demo", ["mobile-nav-link"]));
  const link2 = nav.append(new FakeElement(doc, "link-releases", ["mobile-nav-link"]));
  const outside = doc.append(new FakeElement(doc, "outside"));

  const win = new FakeWindow(width);
  if (!withMatchMedia) win.matchMedia = undefined;

  let canToggle = true;
  const controller = createMobileMenu(
    doc,
    win,
    { toggle, nav, iconOpen, iconClose, links: [link1, link2] },
    { open: () => "Open menu", close: () => "Close menu" },
    () => canToggle,
  );

  return {
    doc,
    win,
    toggle,
    nav,
    iconOpen,
    iconClose,
    link1,
    link2,
    outside,
    controller,
    setCanToggle: (value) => {
      canToggle = value;
    },
  };
}

test("desktop query matches Tailwind xl, where SiteHeader hides the mobile nav", () => {
  assert.equal(MOBILE_MENU_DESKTOP_QUERY, "(min-width: 1280px)");
  assert.equal(MOBILE_MENU_DESKTOP_MIN_WIDTH, 1280);
  assert.equal(isMobileMenuDesktopWidth(1279), false);
  assert.equal(isMobileMenuDesktopWidth(1280), true);
});

test("toggle opens and closes the menu without an outside-click reopen race", () => {
  const s = setup();
  assert.equal(s.controller.isOpen(), false);
  assert.equal(s.nav.classList.contains("hidden"), true);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "false");

  s.toggle.click();
  assert.equal(s.controller.isOpen(), true);
  assert.equal(s.nav.classList.contains("hidden"), false);
  assert.equal(s.iconOpen.classList.contains("hidden"), true);
  assert.equal(s.iconClose.classList.contains("hidden"), false);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "true");
  assert.equal(s.toggle.getAttribute("aria-label"), "Close menu");

  // Clicking inside the nav (not a link) must not count as clicking outside.
  s.nav.click();
  assert.equal(s.controller.isOpen(), true);

  // Clicking the toggle while open closes it and must not be reopened by the document listener.
  s.toggle.click();
  assert.equal(s.controller.isOpen(), false);
  assert.equal(s.nav.classList.contains("hidden"), true);
  assert.equal(s.iconOpen.classList.contains("hidden"), false);
  assert.equal(s.iconClose.classList.contains("hidden"), true);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "false");
  assert.equal(s.toggle.getAttribute("aria-label"), "Open menu");

  // The debounce gate can suppress toggle activation.
  s.setCanToggle(false);
  s.toggle.click();
  assert.equal(s.controller.isOpen(), false);
});

test("clicking outside the nav closes the open menu and resets aria-expanded", () => {
  const s = setup();
  s.toggle.click();
  assert.equal(s.controller.isOpen(), true);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "true");

  s.outside.click();
  assert.equal(s.controller.isOpen(), false);
  assert.equal(s.nav.classList.contains("hidden"), true);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "false");
  assert.equal(s.toggle.getAttribute("aria-label"), "Open menu");
});

test("activating a mobile nav link closes the menu and returns focus to the toggle", async () => {
  const s = setup();
  s.toggle.click();
  s.link1.focus();
  assert.equal(s.doc.activeElement, s.link1);

  s.link1.click();
  assert.equal(s.controller.isOpen(), false);
  assert.equal(s.nav.classList.contains("hidden"), true);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "false");
  assert.equal(s.doc.activeElement, s.toggle);

  // Same-page anchors move focus to the fragment target after the click handler;
  // the deferred focus must re-assert the toggle after that default action.
  s.link1.focus();
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.equal(s.doc.activeElement, s.toggle);
});

test("resizing to desktop closes the menu and returning to mobile keeps it closed", () => {
  const s = setup({ width: 390 });
  s.toggle.click();
  assert.equal(s.controller.isOpen(), true);

  s.win.setViewport(1280);
  assert.equal(s.controller.isOpen(), false);
  assert.equal(s.nav.classList.contains("hidden"), true);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "false");

  s.win.setViewport(390);
  assert.equal(s.controller.isOpen(), false);
  assert.equal(s.nav.classList.contains("hidden"), true);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "false");

  s.toggle.click();
  assert.equal(s.controller.isOpen(), true);
});

test("resize fallback closes the menu at the desktop breakpoint when matchMedia is unavailable", () => {
  const s = setup({ width: 390, withMatchMedia: false });
  s.toggle.click();
  assert.equal(s.controller.isOpen(), true);

  s.win.setViewport(1366);
  assert.equal(s.controller.isOpen(), false);
  assert.equal(s.nav.classList.contains("hidden"), true);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "false");

  s.win.setViewport(390);
  assert.equal(s.controller.isOpen(), false);
  assert.equal(s.toggle.getAttribute("aria-expanded"), "false");
});
