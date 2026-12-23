import { describe, it, expect } from "vitest";
import { discogsOutcomeUrl, iosReturnUrl, openablePage, parseAppLink, parseIosDiscogsReturn } from "../NativeLinks";

const TOKEN = "0123456789abcdef0123456789abcdef";

describe("parseAppLink", () => {
  it("opens the page of a shared collection", () => {
    expect(parseAppLink(`https://vinylkeeper.org/shared/${TOKEN}`)).toEqual({ kind: "page", path: `/shared/${TOKEN}` });
    expect(parseAppLink(`https://vinylkeeper.org/shared/${TOKEN}/?utm=x`)).toEqual({
      kind: "page",
      path: `/shared/${TOKEN}`,
    });
  });

  it("refuses a key that is not one", () => {
    expect(parseAppLink("https://vinylkeeper.org/shared/not-a-key")).toBeNull();
    expect(parseAppLink(`https://vinylkeeper.org/shared/${TOKEN.toUpperCase()}`)).toBeNull();
    expect(parseAppLink(`https://vinylkeeper.org/shared/${TOKEN}/records`)).toBeNull();
  });

  it("reads what Discogs sends back after the authorization", () => {
    expect(parseAppLink("https://vinylkeeper.org/discogs/callback?oauth_token=t&oauth_verifier=v")).toEqual({
      kind: "discogs-authorized",
      oauthToken: "t",
      oauthVerifier: "v",
    });
  });

  it("reads a refusal on the Discogs page", () => {
    expect(parseAppLink("https://vinylkeeper.org/discogs/callback?denied=t")).toEqual({ kind: "discogs-denied" });
  });

  it("ignores an incomplete or oversized return from Discogs", () => {
    expect(parseAppLink("https://vinylkeeper.org/discogs/callback?oauth_token=t")).toBeNull();
    expect(parseAppLink("https://vinylkeeper.org/discogs/callback")).toBeNull();
    expect(parseAppLink(`https://vinylkeeper.org/discogs/callback?oauth_token=${"a".repeat(256)}&oauth_verifier=v`)).toBeNull();
  });

  it("never picks a page of the app: only the two known links open", () => {
    expect(parseAppLink("https://vinylkeeper.org/settings")).toBeNull();
    expect(parseAppLink("https://vinylkeeper.org/admin")).toBeNull();
  });

  it("only trusts https on the site's own host", () => {
    expect(parseAppLink(`http://vinylkeeper.org/shared/${TOKEN}`)).toBeNull();
    expect(parseAppLink(`https://evil.example/shared/${TOKEN}`)).toBeNull();
    expect(parseAppLink(`https://vinylkeeper.org.evil.example/shared/${TOKEN}`)).toBeNull();
    expect(parseAppLink(`https://user@evil.example/shared/${TOKEN}`)).toBeNull();
    expect(parseAppLink("vinylkeeper://shared/x")).toBeNull();
    expect(parseAppLink("not a url")).toBeNull();
  });
});

describe("the Open in the app link of the site", () => {
  it.each(["/", "/dashboard", "/collections", "/collections/42", "/wishlist", "/atlas", "/spinning-now", "/settings"])(
    "opens %s",
    (path) => {
      expect(parseAppLink(`org.vinylkeeper.app://open${path}`)).toEqual({ kind: "page", path });
    }
  );

  it("opens a shared collection and drops the query and the last slash", () => {
    expect(parseAppLink(`org.vinylkeeper.app://open/shared/${TOKEN}/?discogs=connected`)).toEqual({
      kind: "page",
      path: `/shared/${TOKEN}`,
    });
    expect(parseAppLink("org.vinylkeeper.app://open/collections?auth=login")).toEqual({
      kind: "page",
      path: "/collections",
    });
  });

  it.each([
    "org.vinylkeeper.app://open/reset-password",
    "org.vinylkeeper.app://open/confirm-email",
    "org.vinylkeeper.app://open/discogs/callback",
    "org.vinylkeeper.app://open/admin",
    "org.vinylkeeper.app://open/collections/abc",
    "org.vinylkeeper.app://open//evil.example",
    "org.vinylkeeper.app://other/dashboard",
    "org.vinylkeeper.app://user@open/dashboard",
    "org.vinylkeeper.app://open:8080/dashboard",
    "org.vinylkeeper.app://discogs/callback?oauth_token=t&oauth_verifier=v",
  ])("refuses %s", (link) => {
    expect(parseAppLink(link)).toBeNull();
  });

  it("knows the pages worth opening", () => {
    expect(openablePage("/wishlist/")).toBe("/wishlist");
    expect(openablePage("/terms")).toBeNull();
  });
});

describe("discogsOutcomeUrl", () => {
  it("goes to the collections page, where the import dialog tells the outcome", () => {
    expect(discogsOutcomeUrl("connected")).toBe("/collections?discogs=connected");
    expect(discogsOutcomeUrl("a&b")).toBe("/collections?discogs=a%26b");
  });
});

describe("the return of the iOS app", () => {
  it("the page relays the answer of Discogs to the sign-in sheet, without the mark of the back", () => {
    expect(iosReturnUrl("?app=ios&oauth_token=t&oauth_verifier=v")).toBe(
      "org.vinylkeeper.app://discogs/callback?oauth_token=t&oauth_verifier=v");
    expect(iosReturnUrl("?app=ios&denied=t")).toBe("org.vinylkeeper.app://discogs/callback?denied=t");
  });

  it("any other return stays on the page (browser, Android)", () => {
    expect(iosReturnUrl("?oauth_token=t&oauth_verifier=v")).toBeNull();
    expect(iosReturnUrl("?app=android&oauth_token=t")).toBeNull();
  });

  it("the app reads what the sheet hands back, and nothing else", () => {
    expect(parseIosDiscogsReturn("org.vinylkeeper.app://discogs/callback?oauth_token=t&oauth_verifier=v")).toEqual(
      { kind: "discogs-authorized", oauthToken: "t", oauthVerifier: "v" });
    expect(parseIosDiscogsReturn("org.vinylkeeper.app://discogs/callback?denied=t")).toEqual({ kind: "discogs-denied" });
    expect(parseIosDiscogsReturn("org.vinylkeeper.app://discogs/callback?oauth_token=t")).toBeNull();
    expect(parseIosDiscogsReturn("org.vinylkeeper.app://elsewhere?oauth_token=t&oauth_verifier=v")).toBeNull();
    expect(parseIosDiscogsReturn("https://evil.example/discogs/callback?oauth_token=t&oauth_verifier=v")).toBeNull();
    expect(parseIosDiscogsReturn(`org.vinylkeeper.app://discogs/callback?oauth_token=${"x".repeat(300)}&oauth_verifier=v`))
      .toBeNull();
  });
});
