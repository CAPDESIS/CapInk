export const SITE = {
  name: "CapInk",
  url: "https://capink.pro/",
  repoUrl: "https://github.com/CAPDESIS/CapInk",
  releasesUrl: "https://github.com/CAPDESIS/CapInk/releases",
  sponsorUrl: "https://github.com/sponsors/chochy2001",
  manualPdfUrl: "/CapInk-User-Manual.pdf",
  manualMdUrl: "https://github.com/CAPDESIS/CapInk/blob/main/docs/USER_MANUAL.md",
  company: "CAPDESIS S.A. de C.V.",
  year: "2026",
  version: "0.1.0",
} as const;

export const SOFTWARE_SCHEMA = JSON.stringify({
  "@context": "https://schema.org",
  "@type": "SoftwareApplication",
  name: SITE.name,
  applicationCategory: "UtilitiesApplication",
  operatingSystem: "Windows 10, Windows 11, Linux, macOS",
  softwareVersion: SITE.version,
  license: [
    "https://github.com/CAPDESIS/CapInk/blob/main/LICENSE-MIT",
    "https://github.com/CAPDESIS/CapInk/blob/main/LICENSE-APACHE",
  ],
  isAccessibleForFree: true,
  url: SITE.url,
  downloadUrl: SITE.releasesUrl,
  softwareHelp: "https://capink.pro/CapInk-User-Manual.pdf",
  codeRepository: SITE.repoUrl,
  description:
    "Open-source native Rust screen annotation software for classes, live coding, streams, and technical demos. Live Direct2D GPU overlay on Windows with 240Hz+ stylus support, zero idle CPU repaints, OBS-invisible toolbar, cross-platform Rust core, and 40-export C-ABI FFI.",
  author: {
    "@type": "Organization",
    name: "CAPDESIS",
    url: SITE.repoUrl,
  },
  offers: [
    {
      "@type": "Offer",
      name: "CapInk Open Source",
      price: "0",
      priceCurrency: "USD",
    },
    {
      "@type": "Offer",
      name: "CapInk Pro",
      price: "19",
      priceCurrency: "USD",
    },
  ],
});
