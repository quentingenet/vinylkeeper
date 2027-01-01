import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, useLocation } from "react-router-dom";
import CommunityCollectionsPanel from "@components/Collections/CommunityCollectionsPanel";
import type { CollectionListItemResponse } from "@services/CollectionApiService";
import { queryKeys } from "@utils/queryKeys";

const api = vi.hoisted(() => ({ getPublicCollections: vi.fn() }));
vi.mock("@services/CollectionApiService", () => ({ collectionApiService: api }));
vi.mock("@components/Collections/CollectionItem", () => ({
  default: ({ collection }: { collection: CollectionListItemResponse }) => <div>{collection.name}</div>,
}));
vi.mock("@hooks/useDetectMobile", () => ({ default: () => ({ isMobile: false }) }));

const card = (id: number, name: string, ownerUuid: string): CollectionListItemResponse => ({
  id,
  name,
  is_public: true,
  created_at: "2026-12-01T00:00:00Z",
  updated_at: "2026-12-01T00:00:00Z",
  owner: { username: ownerUuid, user_uuid: ownerUuid },
  likes_count: 0,
  is_liked_by_user: false,
  albums_count: 1,
  artists_count: 0,
});
const page = (items: CollectionListItemResponse[]) => ({ items, total: items.length, page: 1, limit: 10, total_pages: 1 });

function LocationSearch() {
  return <p data-testid="search">{useLocation().search}</p>;
}

function LocationState() {
  const location = useLocation();
  return <p data-testid="state">{JSON.stringify(location.state)}</p>;
}

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe("CommunityCollectionsPanel", () => {
  it("fades out the cards of a member just blocked, then lists the community without them", async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    client.setQueryData(
      queryKeys.collections.public.list(1, 6, "likes_count"),
      page([card(1, "Bob's crates", "bob"), card(2, "Alice's shelf", "alice")])
    );
    api.getPublicCollections.mockResolvedValue(page([card(2, "Alice's shelf", "alice")]));

    render(
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={[{ pathname: "/collections", search: "?tab=community", state: { blockedOwnerUuid: "bob" } }]}>
          <CommunityCollectionsPanel columns={3} />
          <LocationState />
        </MemoryRouter>
      </QueryClientProvider>
    );

    // The cached list shows first, the card of the blocked member leaving
    expect(screen.getByTestId("leaving-collection")).toHaveTextContent("Bob's crates");
    expect(api.getPublicCollections).not.toHaveBeenCalled();

    await waitFor(() => expect(screen.queryByText("Bob's crates")).not.toBeInTheDocument(), { timeout: 3000 });
    expect(screen.getByText("Alice's shelf")).toBeInTheDocument();
    expect(api.getPublicCollections).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.getByTestId("state")).toHaveTextContent("null"));
  });

  it("goes back to the page before when the page shown is empty", async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    api.getPublicCollections.mockImplementation((pageNumber: number) =>
      Promise.resolve(
        pageNumber === 3
          ? { ...page([]), page: 3, total_pages: 2 }
          : { ...page([card(pageNumber, `Page ${pageNumber}`, "alice")]), page: pageNumber, total_pages: 2 }
      )
    );

    render(
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={["/collections?tab=community&page=3"]}>
          <CommunityCollectionsPanel columns={3} />
          <LocationSearch />
        </MemoryRouter>
      </QueryClientProvider>
    );

    expect(await screen.findByText("Page 2")).toBeInTheDocument();
    expect(screen.getByTestId("search")).toHaveTextContent("?tab=community&page=2");
  });
});
