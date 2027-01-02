import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { act, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, useLocation } from "react-router-dom";
import MyCollectionsPanel from "@components/Collections/MyCollectionsPanel";

// Menus and dialogs of MUI over whole pages of cards: slow on a busy machine
vi.setConfig({ testTimeout: 20_000 });

const api = vi.hoisted(() => ({ getCollections: vi.fn(), deleteCollection: vi.fn() }));
vi.mock("@services/CollectionApiService", () => ({ collectionApiService: api }));
const screenSize = vi.hoisted(() => ({ isMobile: false }));
vi.mock("@hooks/useDetectMobile", () => ({ default: () => screenSize }));
vi.mock("@hooks/useDiscogsImport", () => ({
  useDiscogsImport: () => ({ latestImport: null, startImport: { mutate: vi.fn(), isPending: false, error: null } }),
}));
vi.mock("@components/Collections/DiscogsImportDialog", () => ({ default: () => null }));
vi.mock("@components/Collections/ModalCollection", () => ({ default: () => null }));
vi.mock("@contexts/UserContext", () => ({
  useUserContext: () => ({ currentUser: { user_uuid: "u-1", username: "me" }, isUserLoggedIn: true }),
}));

const DATE = "2026-12-01T00:00:00Z";
let names: number[] = [];
const list = (page: number, limit: number) => ({
  items: names.slice((page - 1) * limit, page * limit).map((id) => ({
    id,
    name: `Shelf ${id}`,
    is_public: false,
    created_at: DATE,
    updated_at: DATE,
    owner: { username: "me", user_uuid: "u-1" },
    likes_count: 0,
    is_liked_by_user: false,
    albums_count: 1,
    artists_count: 0,
  })),
  total: names.length,
  page,
  limit,
  total_pages: Math.ceil(names.length / limit),
});

const Search = () => <p data-testid="search">{useLocation().search}</p>;
const renderAt = (url: string, columns = 3) => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const ui = (perRow: number) => (
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[url]}>
        <MyCollectionsPanel columns={perRow} />
        <Search />
      </MemoryRouter>
    </QueryClientProvider>
  );
  const view = render(ui(columns));
  return { setColumns: (perRow: number) => view.rerender(ui(perRow)) };
};
/** Past the 300ms the panel waits for before it asks for another page */
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 400)));

beforeEach(() => {
  localStorage.clear();
  screenSize.isMobile = false;
  names = Array.from({ length: 30 }, (_, index) => index + 1);
  api.getCollections.mockImplementation((page: number, limit: number) => Promise.resolve(list(page, limit)));
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe("MyCollectionsPanel", () => {
  it("sends one request for the list, whatever the number of cards", async () => {
    localStorage.setItem("vk_collections_page_size", "12");
    renderAt("/collections");

    await screen.findByText("Shelf 12");
    await settle();

    expect(api.getCollections.mock.calls).toEqual([[1, 12]]);
  });

  it("keeps the first collection on screen with another size, for one request", async () => {
    renderAt("/collections?page=3&page_size=6");
    await screen.findByText("Shelf 13");

    await userEvent.click(screen.getByLabelText("Per page"));
    await userEvent.click(within(await screen.findByRole("listbox")).getByRole("option", { name: "12" }));
    await screen.findByText("Shelf 24");
    await settle();

    expect(screen.getByText("Shelf 13")).toBeInTheDocument();
    expect(api.getCollections.mock.calls).toEqual([[3, 6], [2, 12]]);
  });

  it("follows the cards per row without asking for the old page at the new size", async () => {
    const view = renderAt("/collections?page=3&page_size=6");
    await screen.findByText("Shelf 13");

    view.setColumns(5);
    await screen.findByText("Shelf 20");
    await settle();

    expect(screen.getByText("Shelf 13")).toBeInTheDocument();
    expect(api.getCollections.mock.calls).toEqual([[3, 6], [2, 10]]);
  });

  it("goes back to the last page left once the only collection of a page is deleted", async () => {
    names = [1, 2, 3, 4, 5, 6, 7];
    api.deleteCollection.mockImplementation((id: number) => {
      names = names.filter((name) => name !== id);
      return Promise.resolve({ message: "ok" });
    });
    renderAt("/collections?page=2&page_size=6");
    await screen.findByText("Shelf 7");

    await userEvent.click(screen.getByRole("button", { name: /delete/i }));
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByRole("textbox"), "DELETE");
    await userEvent.click(within(dialog).getByRole("button", { name: /delete/i }));

    await waitFor(() => expect(screen.getByText("Shelf 1")).toBeInTheDocument(), { timeout: 3000 });
    expect(screen.getByTestId("search")).toHaveTextContent(/^$/);
  });

  it.each([
    ["a phone", true, 1, { aspectRatio: "3 / 2" }],
    ["a phone", true, 2, { aspectRatio: "3 / 2" }],
    ["a phone", true, 3, { height: "120px" }],
    ["a computer", false, 1, { aspectRatio: "3 / 2" }],
    ["a computer", false, 2, { aspectRatio: "3 / 2" }],
    ["a computer", false, 3, { height: "220px" }],
  ])("sizes the cards of %s (mobile: %s) for %i collections", async (_screen, isMobile, count, cover) => {
    screenSize.isMobile = isMobile;
    names = names.slice(0, count);
    renderAt("/collections", 2);
    await screen.findByText("Shelf 1");

    expect(screen.getAllByTestId("cover-mosaic-fallback")[0]).toHaveStyle(cover);
  });

  it("keeps the compact card on the last page of a longer list", async () => {
    screenSize.isMobile = true;
    names = names.slice(0, 7);
    renderAt("/collections?page=2&page_size=6", 2);
    await screen.findByText("Shelf 7");

    expect(screen.getByTestId("cover-mosaic-fallback")).toHaveStyle({ height: "120px" });
  });
});
