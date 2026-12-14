export function getUrl(input: any): string {
  let url = "";
  if (typeof input === "string") {
    url = input;
  } else if (input && typeof input === "object") {
    if (input.id && typeof input.id === "string") {
      url = input.id;
    }
  }

  if (url.startsWith("content")) {
    url = url.replace(/^content/, "");
  }

  url = url.replace(/\.(mdx|md)$/, "");

  if (url === "/docs/index") {
    url = "/docs";
  }

  if (!url.startsWith("/")) {
    url = `/${url}`;
  }

  // next.config sets trailingSlash, so the export writes name/index.html and
  // name/index.txt. A link without the slash makes the router prefetch
  // /name.txt, which does not exist.
  if (!url.endsWith("/") && !/\.[a-z0-9]+$/i.test(url)) {
    url = `${url}/`;
  }
  return url;
}
