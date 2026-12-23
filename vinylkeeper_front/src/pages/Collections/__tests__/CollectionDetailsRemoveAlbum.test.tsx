import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import CollectionDetails from "@pages/Collections/CollectionDetails";

const api = vi.hoisted(() => ({
  getCollectionDetails: vi.fn(),
  getCollectionRecordsPaginated: vi.fn(),
  getCollectionArtistsPaginated: vi.fn(),
  searchCollectionItems: vi.fn(),
  removeAlbumFromCollection: vi.fn(),
}));

vi.mock("@services/CollectionApiService", () => ({ collectionApiService: api }));
vi.mock("@services/ExternalReferenceService", () => ({ externalReferenceApiService: {} }));
vi.mock("@hooks/useDetectMobile", () => ({ default: () => ({ isMobile: false }) }));
vi.mock("@hooks/useWishlist", () => ({
  useWishlist: () => ({ wishlistItems: [], totalPages: 0, total: 0, wishlistLoading: false }),
}));
vi.mock("@contexts/AddRecordContext", () => ({ useAddRecord: () => ({ openAddRecord: vi.fn() }) }));
vi.mock("@contexts/UserContext", () => ({
  useUserContext: () => ({ currentUser: { user_uuid: "owner-uuid" }, isUserLoggedIn: true }),
}));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

const pressing = (id: number, title: string) => ({
  id,
  external_album_id: String(1000 + id),
  title,
  image_url: "",
  artist_name: "",
  created_at: "2026-12-01T12:00:00Z",
  updated_at: "2026-12-01T12:00:00Z",
  copies_count: 1,
  copies: [],
});

const record = (id: number, title: string) => ({
  work_key: `r${id}`,
  title,
  image_url: "",
  pressings: [pressing(id, title)],
  pressings_count: 1,
  copies_count: 1,
  created_at: "2026-12-01T12:00:00Z",
  updated_at: "2026-12-01T12:00:00Z",
});

const page = (items: ReturnType<typeof record>[]) => ({
  items,
  total: items.length,
  page: 1,
  limit: 8,
  total_pages: items.length ? 1 : 0,
});

const renderPage = () =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MemoryRouter initialEntries={["/collections/207"]}>
        <Routes>
          <Route path="/collections/:id" element={<CollectionDetails />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>
  );

describe("CollectionDetails, removing an album", () => {
  it("refetches the records once the album is removed, and the album leaves the grid", async () => {
    api.getCollectionDetails.mockResolvedValue({
      id: 207,
      name: "My shelf",
      description: "",
      is_public: false,
      owner: { user_uuid: "owner-uuid", username: "owner" },
      owner_uuid: "owner-uuid",
    });
    const before = page([record(3838, "Les Missiles - Je N'En Veux Pas D'Autre Que Toi"), record(12, "Zoo - Zoo")]);
    const after = page([record(12, "Zoo - Zoo")]);
    api.getCollectionRecordsPaginated.mockResolvedValueOnce(before).mockResolvedValue(after);
    api.removeAlbumFromCollection.mockResolvedValue(null);

    renderPage();
    const user = userEvent.setup();

    const title = await screen.findByText("Je N'En Veux Pas D'Autre Que Toi");
    const card = title.closest(".MuiCard-root") as HTMLElement;
    await user.click(within(card).getByRole("button", { name: "Remove" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: /remove/i }));

    expect(api.removeAlbumFromCollection).toHaveBeenCalledTimes(1);
    expect(api.removeAlbumFromCollection).toHaveBeenCalledWith(207, 3838);
    await waitFor(() =>
      expect(screen.queryByText("Je N'En Veux Pas D'Autre Que Toi")).not.toBeInTheDocument()
    );
    expect(screen.getByTitle("Zoo - Zoo")).toBeInTheDocument();
    expect(api.getCollectionRecordsPaginated).toHaveBeenCalledTimes(2);
  });

  it("takes the card away at once, even when the refetch never answers", async () => {
    api.getCollectionDetails.mockResolvedValue({
      id: 207,
      name: "My shelf",
      description: "",
      is_public: false,
      owner: { user_uuid: "owner-uuid", username: "owner" },
      owner_uuid: "owner-uuid",
    });
    const before = page([record(3838, "Les Missiles - Je N'En Veux Pas D'Autre Que Toi"), record(12, "Zoo - Zoo")]);
    api.getCollectionRecordsPaginated.mockResolvedValueOnce(before).mockReturnValue(new Promise(() => {}));
    api.removeAlbumFromCollection.mockResolvedValue(null);

    renderPage();
    const user = userEvent.setup();

    const title = await screen.findByText("Je N'En Veux Pas D'Autre Que Toi");
    const card = title.closest(".MuiCard-root") as HTMLElement;
    await user.click(within(card).getByRole("button", { name: "Remove" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: /remove/i }));

    await waitFor(() =>
      expect(screen.queryByText("Je N'En Veux Pas D'Autre Que Toi")).not.toBeInTheDocument()
    );
    expect(screen.getByTitle("Zoo - Zoo")).toBeInTheDocument();
    expect(api.removeAlbumFromCollection).toHaveBeenCalledTimes(1);
  });
});
