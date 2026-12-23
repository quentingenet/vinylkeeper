import { EGlobalUrls, sharedCollectionUrl } from "./GlobalUrls";

/** The host whose links open the app (Android App Links, verified through its assetlinks.json). */
export const APP_LINK_HOST = "vinylkeeper.org";

/** The page Discogs sends the user back to, which opens the app. */
export const DISCOGS_CALLBACK_PATH: string = EGlobalUrls.DISCOGS_CALLBACK;

/** What a link opened in the app asks for. Anything else is ignored: a link never picks any page. */
export type AppLinkTarget =
  | { kind: "page"; path: string }
  | { kind: "discogs-authorized"; oauthToken: string; oauthVerifier: string }
  | { kind: "discogs-denied" };

/**
 * The scheme of the apps: on iOS, the return from Discogs caught by its sign-in sheet (DiscogsAuthSessionPlugin);
 * on Android, the "Open in the app" link of the site.
 */
export const IOS_APP_SCHEME = "org.vinylkeeper.app";
export const IOS_DISCOGS_RETURN = `${IOS_APP_SCHEME}://discogs/callback`;
/** The mark the back adds to the callback of the iOS app (ios_callback), kept by Discogs */
export const IOS_CALLBACK_PARAM = "app";

/**
 * The link of the "Open in the app" button of the site: org.vinylkeeper.app://open/<page>, sent to the
 * Android app only (intent with its package). It carries a page and nothing else: the app keeps its own session.
 */
export const APP_OPEN_HOST = "open";
const SHARE_TOKEN_PART = "[0-9a-f]{32}";
const SHARE_TOKEN = new RegExp(`^${SHARE_TOKEN_PART}$`);

// A route of EGlobalUrls with its parameter replaced by what it accepts
const routePattern = (route: EGlobalUrls, param: string, part: string) =>
  new RegExp(`^${route.replace(param, part)}$`);

// The pages it may open. The query is dropped: some parameters start an action (?discogs=, ?auth=)
const OPENABLE_ROUTES = new Set<string>([
  EGlobalUrls.ROOT,
  EGlobalUrls.DASHBOARD,
  EGlobalUrls.COLLECTIONS,
  EGlobalUrls.WISHLIST,
  EGlobalUrls.ATLAS,
  EGlobalUrls.SPINNING_NOW,
  EGlobalUrls.SETTINGS,
]);
const OPENABLE_PATTERNS: RegExp[] = [
  routePattern(EGlobalUrls.COLLECTION_DETAILS, ":id", "[0-9]{1,12}"),
  routePattern(EGlobalUrls.SHARED_COLLECTION, ":token", SHARE_TOKEN_PART),
];
const MAX_PARAM_LENGTH = 255;

type DiscogsReturn = Extract<AppLinkTarget, { kind: "discogs-authorized" | "discogs-denied" }>;

/** What Discogs sent back: the authorization, its refusal, or nothing usable. */
function discogsReturn(params: URLSearchParams): DiscogsReturn | null {
  const token = params.get("oauth_token") ?? "";
  const verifier = params.get("oauth_verifier") ?? "";
  if (params.has("denied")) return { kind: "discogs-denied" };
  if (token && verifier && token.length <= MAX_PARAM_LENGTH && verifier.length <= MAX_PARAM_LENGTH) {
    return { kind: "discogs-authorized", oauthToken: token, oauthVerifier: verifier };
  }
  return null;
}

/** The address the iOS sign-in sheet hands back (org.vinylkeeper.app://discogs/callback?...). */
export function parseIosDiscogsReturn(rawUrl: string): DiscogsReturn | null {
  if (!rawUrl.startsWith(`${IOS_DISCOGS_RETURN}?`)) return null;
  return discogsReturn(new URLSearchParams(rawUrl.slice(IOS_DISCOGS_RETURN.length + 1)));
}

/** The page of the site worth opening in the app, or null (a page that finishes something, an unknown one). */
export function openablePage(pathname: string): string | null {
  const path = pathname.length > 1 ? pathname.replace(/\/$/, "") : pathname;
  return OPENABLE_ROUTES.has(path) || OPENABLE_PATTERNS.some((page) => page.test(path)) ? path : null;
}

export function parseAppLink(rawUrl: string): AppLinkTarget | null {
  let url: URL;
  try {
    url = new URL(rawUrl);
  } catch {
    return null;
  }
  if (url.protocol === `${IOS_APP_SCHEME}:` && url.host === APP_OPEN_HOST && !url.username && !url.port) {
    const path = openablePage(url.pathname || "/");
    return path ? { kind: "page", path } : null;
  }
  if (url.protocol !== "https:" || url.hostname !== APP_LINK_HOST) return null;

  const share = /^\/shared\/([^/]+)\/?$/.exec(url.pathname);
  if (share) {
    return SHARE_TOKEN.test(share[1]) ? { kind: "page", path: sharedCollectionUrl(share[1]) } : null;
  }

  return url.pathname === DISCOGS_CALLBACK_PATH ? discogsReturn(url.searchParams) : null;
}

/** The page of the app that tells how the Discogs connection ended (it opens the import dialog). */
export const discogsOutcomeUrl = (outcome: string): string =>
  `${EGlobalUrls.COLLECTIONS}?discogs=${encodeURIComponent(outcome)}`;

/**
 * The return of the iOS app (marked app=ios by the back): the same answer of Discogs, on the address its
 * sign-in sheet waits for. Null for any other return.
 */
export function iosReturnUrl(search: string): string | null {
  const params = new URLSearchParams(search);
  if (params.get(IOS_CALLBACK_PARAM) !== "ios") return null;
  params.delete(IOS_CALLBACK_PARAM);
  return `${IOS_DISCOGS_RETURN}?${params.toString()}`;
}
