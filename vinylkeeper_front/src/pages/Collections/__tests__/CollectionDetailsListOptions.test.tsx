import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { render, screen, cleanup, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import CollectionDetails from "@pages/Collections/CollectionDetails";

// Menus and dialogs of MUI over whole pages of cards: slow on a busy machine
vi.setConfig({ testTimeout: 20_000 });

const api = vi.hoisted(() => ({
  getCollectionDetails: vi.fn(),
  getCollectionRecordsPaginated: vi.fn(),
  getCollectionArtistsPaginated: vi.fn(),
  searchCollectionItems: vi.fn(),
  removeArtistFromCollection: vi.fn(),
}));
const wishlist = vi.hoisted(() => vi.fn());
const grid = vi.hoisted(() => ({ columns: 4, gap: 16 }));

vi.mock("@services/CollectionApiService", () => ({ collectionApiService: api }));
vi.mock("@services/ExternalReferenceService", () => ({
  externalReferenceApiService: { getUserWishlistPaginated: wishlist },
}));
vi.mock("@hooks/useDetectMobile", () => ({ default: () => ({ isMobile: false }) }));
vi.mock("@hooks/useGridLayout", () => ({ useGridLayout: () => ({ rulerRef: { current: null }, layout: { ...grid } }) }));
vi.mock("@contexts/AddRecordContext", () => ({ useAddRecord: () => ({ openAddRecord: vi.fn() }) }));
vi.mock("@contexts/UserContext", () => ({
  useUserContext: () => ({ currentUser: { user_uuid: "owner-uuid" }, isUserLoggedIn: true }),
}));

const TOTAL = 100;
const DATE = "2026-12-01T12:00:00Z";
const pageOf = <T,>(page: number, limit: number, item: (index: number) => T) => ({
  items: Array.from({ length: limit }, (_, index) => item((page - 1) * limit + index)),
  total: TOTAL,
  page,
  limit,
  total_pages: Math.ceil(TOTAL / limit),
});
const record = (id: number) => ({
  work_key: `r${id}`,
  title: `Artist - Album ${id}`,
  image_url: "https://i.discogs.com/cover.jpeg",
  pressings: [
    {
      id,
      external_album_id: String(1000 + id),
      title: `Artist - Album ${id}`,
      image_url: "https://i.discogs.com/cover.jpeg",
      created_at: DATE,
      updated_at: DATE,
      copies_count: 1,
      copies: [],
    },
  ],
  pressings_count: 1,
  copies_count: 1,
  created_at: DATE,
  updated_at: DATE,
});

const page = () => (
  <MemoryRouter initialEntries={["/collections/7"]}>
    <Routes>
      <Route path="/collections/:id" element={<CollectionDetails />} />
    </Routes>
  </MemoryRouter>
);
const renderPage = () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: 60_000 } } });
  const ui = () => <QueryClientProvider client={client}>{page()}</QueryClientProvider>;
  const view = render(ui());
  return { rerender: () => view.rerender(ui()) };
};

const choose = async (field: string, option: string) => {
  const user = userEvent.setup();
  await user.click(screen.getByLabelText(field));
  await user.click(within(await screen.findByRole("listbox")).getByRole("option", { name: option }));
};
const options = async (field: string) => {
  const user = userEvent.setup();
  await user.click(screen.getByLabelText(field));
  const names = within(await screen.findByRole("listbox"))
    .getAllByRole("option")
    .map((option) => option.textContent);
  await user.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("listbox")).not.toBeInTheDocument());
  return names;
};

beforeEach(() => {
  localStorage.clear();
  grid.columns = 4;
  api.getCollectionDetails.mockResolvedValue({
    id: 7,
    name: "My shelf",
    description: "",
    is_public: false,
    owner: { user_uuid: "owner-uuid", username: "owner" },
    owner_uuid: "owner-uuid",
  });
  api.getCollectionRecordsPaginated.mockImplementation((_id: number, number: number, limit: number) =>
    Promise.resolve(pageOf(number, limit, record))
  );
  api.getCollectionArtistsPaginated.mockImplementation((_id: number, number: number, limit: number) =>
    Promise.resolve(
      pageOf(number, limit, (id) => ({
        id,
        external_artist_id: String(id + 1),
        title: `Name ${id}`,
        created_at: DATE,
        updated_at: DATE,
      }))
    )
  );
  wishlist.mockImplementation((number: number, limit: number) =>
    Promise.resolve(
      pageOf(number, limit, (id) => ({
        id,
        external_id: String(id + 1),
        title: `Wanted ${id}`,
        entity_type: "artist",
        created_at: DATE,
      }))
    )
  );
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe("CollectionDetails, order and cards per page", () => {
  it("sorts the albums by artist or by album, from the first page", async () => {
    renderPage();
    await screen.findByText("Album 0");
    await userEvent.click(screen.getByRole("button", { name: "2" }));
    await screen.findByText("Album 8");

    expect(await options("Sort Order")).toEqual(["Newest first", "Oldest first", "Artist (A-Z)", "Album (A-Z)"]);
    await choose("Sort Order", "Album (A-Z)");
    await waitFor(() => expect(api.getCollectionRecordsPaginated).toHaveBeenLastCalledWith(7, 1, 8, "title"));
    await choose("Sort Order", "Artist (A-Z)");
    await waitFor(() => expect(api.getCollectionRecordsPaginated).toHaveBeenLastCalledWith(7, 1, 8, "artist"));
  });

  it("sorts the artists by name when the albums are sorted by album, and gives the order back", async () => {
    renderPage();
    await screen.findByText("Album 0");
    await choose("Sort Order", "Album (A-Z)");

    await userEvent.click(screen.getByRole("tab", { name: /artists/i }));
    await screen.findByText("Name 0");
    expect(api.getCollectionArtistsPaginated).toHaveBeenCalledWith(7, 1, 8, "artist");
    expect(screen.getByLabelText("Sort Order")).toHaveTextContent("Name (A-Z)");
    expect(await options("Sort Order")).toEqual(["Newest first", "Oldest first", "Name (A-Z)"]);

    await userEvent.click(screen.getByRole("tab", { name: /wishlist/i }));
    await screen.findByText("Wanted 0");
    expect(wishlist).toHaveBeenCalledWith(1, 8, "owner-uuid", "title", undefined);
  });

  it("keeps the first record on screen with another size, for one request", async () => {
    renderPage();
    await screen.findByText("Album 0");
    await userEvent.click(screen.getByRole("button", { name: "3" }));
    await screen.findByText("Album 16");
    api.getCollectionRecordsPaginated.mockClear();

    await choose("Per page", "12");

    // The 17th record is on the second page of 12
    await screen.findByText("Album 12");
    expect(screen.getByText("Album 16")).toBeInTheDocument();
    expect(api.getCollectionRecordsPaginated.mock.calls).toEqual([[7, 2, 12, "newest"]]);
    expect(localStorage.getItem("vk_records_page_size")).toBe("12");
  });

  it("follows the cards per row, with full rows and one request", async () => {
    const view = renderPage();
    await screen.findByText("Album 0");
    expect(api.getCollectionRecordsPaginated.mock.calls).toEqual([[7, 1, 8, "newest"]]);
    await userEvent.click(screen.getByRole("button", { name: "3" }));
    await screen.findByText("Album 16");
    api.getCollectionRecordsPaginated.mockClear();

    grid.columns = 3;
    view.rerender();

    // The 17th record is on the second page of 9
    await screen.findByText("Album 17");
    expect(screen.getByText("Album 16")).toBeInTheDocument();
    expect(api.getCollectionRecordsPaginated.mock.calls).toEqual([[7, 2, 9, "newest"]]);
    expect(await options("Per page")).toEqual(["9", "12", "24", "48"]);
  });

  it("opens with the size chosen at the last visit", async () => {
    localStorage.setItem("vk_records_page_size", "48");
    renderPage();
    await screen.findByText("Album 47");
    expect(api.getCollectionRecordsPaginated.mock.calls).toEqual([[7, 1, 48, "newest"]]);
  });

  it("offers no page size for the results of a search, which have no pages", async () => {
    api.searchCollectionItems.mockResolvedValue({ albums: record(3).pressings, artists: [] });
    renderPage();
    await screen.findByText("Album 0");

    await userEvent.type(screen.getByRole("textbox"), "album");

    await waitFor(() => expect(screen.queryByLabelText("Per page")).not.toBeInTheDocument());
    expect(screen.getByLabelText("Sort Order")).toBeInTheDocument();
  });

  it("takes a removed artist away at once with another size than the default", async () => {
    localStorage.setItem("vk_records_page_size", "24");
    api.removeArtistFromCollection.mockResolvedValue(null);
    renderPage();
    await screen.findByText("Album 0");
    await userEvent.click(screen.getByRole("tab", { name: /artists/i }));
    const name = await screen.findByText("Name 20");
    api.getCollectionArtistsPaginated.mockReturnValue(new Promise(() => {}));

    await userEvent.click(within(name.closest(".MuiCard-root") as HTMLElement).getByRole("button", { name: "Remove" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: /remove/i }));

    await waitFor(() => expect(screen.queryByText("Name 20")).not.toBeInTheDocument());
    expect(screen.getByText("Name 21")).toBeInTheDocument();
  });

  it("loads the covers as they come near the screen", async () => {
    renderPage();
    await screen.findByText("Album 0");
    expect(screen.getAllByRole("img").every((cover) => cover.getAttribute("loading") === "lazy")).toBe(true);
  });
});
