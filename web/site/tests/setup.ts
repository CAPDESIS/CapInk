// Baseline browser API mocks are installed here so app modules that read
// matchMedia at import time always see a deterministic, controllable object.
// Per-test reset/control helpers live in tests/helpers/env.ts.

type MediaChangeListener = (event: { matches: boolean; media: string }) => void;

export interface MockMediaQueryList extends MediaQueryList {
  matches: boolean;
  media: string;
  setMatches: (matches: boolean) => void;
  dispatchChange: (matches?: boolean) => void;
  listenerCount: () => number;
}

interface TestMediaRegistry {
  queries: Map<string, MockMediaQueryList>;
  listeners: Map<string, Set<MediaChangeListener>>;
}

const registry: TestMediaRegistry = {
  queries: new Map(),
  listeners: new Map(),
};

function createMockMediaQueryList(query: string): MockMediaQueryList {
  const listeners = new Set<MediaChangeListener>();
  registry.listeners.set(query, listeners);
  const mql = {
    media: query,
    matches: false,
    onchange: null,
    addEventListener(type: string, cb: EventListenerOrEventListenerObject | null) {
      if (type !== "change" || !cb) return;
      if (typeof cb === "function") listeners.add(cb as unknown as MediaChangeListener);
      else if (typeof cb.handleEvent === "function") {
        listeners.add((event) => cb.handleEvent(event as unknown as Event));
      }
    },
    removeEventListener(type: string, cb: EventListenerOrEventListenerObject | null) {
      if (type !== "change" || !cb) return;
      listeners.clear();
    },
    addListener(cb: MediaChangeListener) {
      if (cb) listeners.add(cb);
    },
    removeListener(cb: MediaChangeListener) {
      listeners.delete(cb);
    },
    dispatchEvent(event: Event) {
      for (const cb of Array.from(listeners)) cb(event as unknown as { matches: boolean; media: string });
      return true;
    },
    setMatches(matches: boolean) {
      mql.matches = matches;
    },
    dispatchChange(matches?: boolean) {
      if (typeof matches === "boolean") mql.matches = matches;
      for (const cb of Array.from(listeners)) cb({ matches: mql.matches, media: query });
    },
    listenerCount: () => listeners.size,
  } as unknown as MockMediaQueryList;
  return mql;
}

function getMediaQueryList(query: string): MockMediaQueryList {
  let mql = registry.queries.get(query);
  if (!mql) {
    mql = createMockMediaQueryList(query);
    registry.queries.set(query, mql);
  }
  return mql;
}

function resetMediaRegistry() {
  registry.queries.clear();
  registry.listeners.clear();
}

function installMatchMedia() {
  const matchMedia = (query: string) => getMediaQueryList(query);
  Object.defineProperty(window, "matchMedia", {
    configurable: true,
    writable: true,
    value: matchMedia,
  });
  if (typeof globalThis !== "undefined") {
    Object.defineProperty(globalThis, "matchMedia", {
      configurable: true,
      writable: true,
      value: matchMedia,
    });
  }
}

if (typeof window !== "undefined") {
  installMatchMedia();
}

Object.defineProperty(globalThis, "__capinkTestMedia", {
  configurable: true,
  value: {
    get: getMediaQueryList,
    reset: resetMediaRegistry,
    install: installMatchMedia,
  },
});
