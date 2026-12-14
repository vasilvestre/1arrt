import type { Metadata } from "next";

import settings from "@/content/settings/config.json";

export const DEFAULT_SEO: Metadata = {
  metadataBase: new URL(settings.siteUrl),
  title: {
    default: settings.title,
    template: "%s",
  },
  generator: "Next.js",
  applicationName: settings.applicationName,
  publisher: settings.publisher,
  description: settings.description,
  openGraph: {
    type: "website",
    locale: "en_US",
    url: settings.siteUrl,
    title: settings.title,
    description: settings.description,
    siteName: settings.title,
  },
  keywords: settings.keywords,
};
