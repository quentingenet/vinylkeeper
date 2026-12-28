import { describe, it, expect, vi, afterEach, beforeEach } from "vitest";
import { render, screen, cleanup, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import SpinningNow from "@pages/SpinningNow/SpinningNow";
import type {
  SpinningNowAlbum,
  SpinningNowFilters,
  SpinningNowOptions,
  SpinningNowResult,
  SpinningNowShuffle,
  SpinningNowSource,
} from "@models/ISpinningNow";

type Pick = (
  filters: SpinningNowFilters,
  source: SpinningNowSource,
  limit?: number,
  shuffle?: SpinningNowShuffle
) => Promise<SpinningNowResult>;

const api = vi.hoisted(() => ({
  getOptions: vi.fn<(source: SpinningNowSource) => Promise<SpinningNowOptions>>(),
  pick: vi.fn<Pick>(),
}));
const mobileState = vi.hoisted(() => ({ isMobile: false }));

vi.mock("@hooks/useDetectMobile", () => ({ default: () => mobileState }));

const addRecord = vi.hoisted(() => ({ openAddRecord: vi.fn() }));
vi.mock("@contexts/AddRecordContext", () => ({ useAddRecord: () => addRecord }));

// The wait itself is tested with the button
vi.mock("@components/SpinningNow/filtersButtonDelay", () => ({ FILTERS_BUTTON_DELAY_MS: 0 }));

vi.mock("@services/SpinningNowApiService", () => ({ spinningNowApiService: api, SPINNING_NOW_PAGE_SIZE: 12 }));
vi.mock("@components/Modals/PlaybackModal", () => ({
  default: ({ isOpen, item, onAdd }: { isOpen: boolean; item: { title: string } | null; onAdd?: () => void }) =>
    isOpen ? (
      <div data-testid="playback">
        {item?.title}
        {onAdd && <button onClick={onAdd}>Add this record</button>}
      </div>
    ) : null,
}));

const NO_FILTERS = { moods: [], eras: [], genres: [], collections: [] };
const MINE: SpinningNowSource = { scope: "mine", hideOwned: false };
const COMMUNITY: SpinningNowSource = { scope: "community", hideOwned: false };

const collections = [
  { id: 7, name: "Mine", albums_count: 3 },
  { id: 8, name: "Sundays", albums_count: 1 },
];

const mineOptions: SpinningNowOptions = {
  total_albums: 3,
  moods: [{ name: "laid_back", description: "Relaxed.", albums_count: 2 }],
  eras: [{ decade: 1970, albums_count: 3 }],
  genres: [{ name: "Jazz", albums_count: 2 }],
  collections,
};

const communityOptions: SpinningNowOptions = {
  total_albums: 40,
  moods: [{ name: "laid_back", description: "Relaxed.", albums_count: 12 }],
  eras: [{ decade: 1970, albums_count: 20 }],
  genres: [
    { name: "Jazz", albums_count: 15 },
    { name: "Reggae", albums_count: 9 },
  ],
  collections,
};

const owned: SpinningNowAlbum = {
  id: 1, external_album_id: "509137", title: "Bob Marley - Uprising", artist_name: "Bob Marley",
  image_url: null, year: 1980, genres: ["Reggae"], styles: ["Reggae"], moods: ["laid_back"],
  collections: [{ id: 7, name: "Mine" }],
};

const notOwned: SpinningNowAlbum = {
  id: 2, external_album_id: "249504", title: "Miles Davis - Kind Of Blue", artist_name: "Miles Davis",
  image_url: null, year: 1959, genres: ["Jazz"], styles: ["Modal"], moods: [], collections: [],
};

const renderPage = (state?: unknown) =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MemoryRouter initialEntries={[{ pathname: "/spinning-now", state }]}>
        <SpinningNow />
      </MemoryRouter>
    </QueryClientProvider>
  );

const openFilters = async (user = userEvent.setup()) => {
  await user.click(await screen.findByRole("button", { name: /^Filters/ }));
  return screen.findByRole("dialog", { name: "Filters" });
};
const closeFilters = async (user = userEvent.setup()) => {
  await user.click(screen.getByRole("button", { name: "Close" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Filters" })).not.toBeInTheDocument());
};

const lastPick = () => api.pick.mock.calls[api.pick.mock.calls.length - 1];
/** The shuffle of the last page asked */
const lastShuffle = (): SpinningNowShuffle => {
  const shuffle = lastPick()[3];
  if (!shuffle) throw new Error("no shuffle sent");
  return shuffle;
};

beforeEach(() => {
  api.getOptions.mockImplementation(async (source: SpinningNowSource) =>
    source.scope === "mine" ? mineOptions : communityOptions
  );
  api.pick.mockResolvedValue({ total: 2, items: [owned, notOwned] });
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  mobileState.isMobile = false;
});

describe("SpinningNow page", () => {
  it("starts on the whole community, the first page of a shuffle", async () => {
    renderPage();

    expect(await screen.findByText("Kind Of Blue")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "From all community" })).not.toBeInTheDocument();
    await openFilters();
    expect(screen.getByRole("button", { name: "From all community" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText(/^Records drawn from the community's public collections and wishlists\./)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Reggae (9)" })).toBeInTheDocument();
    expect(api.getOptions).toHaveBeenCalledWith(COMMUNITY);
    expect(lastPick().slice(0, 3)).toEqual([NO_FILTERS, COMMUNITY, 12]);
    expect(lastShuffle().page).toBe(1);
    expect(lastShuffle().seed).toMatch(/^[0-9a-f]{16}$/);
  });

  it("never offers to choose among collections in the community", async () => {
    renderPage();
    await openFilters();

    await screen.findByRole("button", { name: "Reggae (9)" });
    expect(screen.queryByRole("button", { name: "Collection" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Sundays (1)" })).not.toBeInTheDocument();
  });

  it.each([
    [collections, "My collections"],
    [[collections[0]], "My collection"],
    [[], "My collection"],
  ])("names the user's side after their collections (%#)", async (userCollections, label) => {
    api.getOptions.mockResolvedValue({ ...communityOptions, collections: userCollections });
    renderPage();
    await openFilters();

    expect(await screen.findByRole("button", { name: label })).toHaveAttribute("aria-pressed", "false");
  });

  it("switches to the user's own records and their collections", async () => {
    const user = userEvent.setup();
    renderPage();
    await openFilters(user);

    await user.click(await screen.findByRole("button", { name: "My collections" }));

    expect(await screen.findByRole("button", { name: "Sundays (1)" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "My collections" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("The more records you add, the better your picks get.")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("switch", { name: "Hide the ones I have" })).not.toBeInTheDocument());
    await waitFor(() => expect(lastPick()[1]).toEqual(MINE));

    await user.click(screen.getByRole("button", { name: "Sundays (1)" }));
    await waitFor(() => expect(lastPick()[0]).toEqual({ ...NO_FILTERS, collections: [8] }));
  });

  it("does not apply a filter the other side does not offer, and keeps it for its side", async () => {
    const user = userEvent.setup();
    renderPage();
    await openFilters(user);

    await user.click(await screen.findByRole("button", { name: "Reggae (9)" }));
    await waitFor(() => expect(lastPick()[0]).toEqual({ ...NO_FILTERS, genres: ["Reggae"] }));

    await user.click(screen.getByRole("button", { name: "My collections" }));
    await waitFor(() => expect(lastPick()[1]).toEqual(MINE));
    expect(lastPick()[0]).toEqual(NO_FILTERS);
    // Not offered there: no chip to unselect, nothing to clear
    expect(screen.queryByRole("button", { name: "Clear filters" })).not.toBeInTheDocument();
    // No request ever left with the filter of the other side
    expect(api.pick.mock.calls.filter(([filters, source]) => source.scope === "mine" && filters.genres.length)).toEqual([]);

    await user.click(screen.getByRole("button", { name: "From all community" }));
    expect(await screen.findByRole("button", { name: "Reggae (9)" })).toHaveAttribute("aria-pressed", "true");
  });

  it("hides the records the user has when asked", async () => {
    const user = userEvent.setup();
    renderPage();
    await openFilters(user);

    await user.click(await screen.findByRole("switch", { name: "Hide the ones I have" }));

    const hiding = { scope: "community", hideOwned: true };
    await waitFor(() => expect(api.getOptions).toHaveBeenLastCalledWith(hiding));
    await waitFor(() => expect(lastPick()[1]).toEqual(hiding));
    expect(lastShuffle().page).toBe(1);
  });

  it("pages through the shuffle, and a new shuffle starts again on page 1", async () => {
    api.pick.mockResolvedValue({ total: 30, items: [owned, notOwned] });
    const user = userEvent.setup();
    renderPage();

    await screen.findByText("Kind Of Blue");
    const firstSeed = lastShuffle().seed;
    await user.click(screen.getByRole("button", { name: "3" }));
    await waitFor(() => expect(lastShuffle()).toEqual({ seed: firstSeed, page: 3 }));

    await user.click(screen.getByRole("button", { name: "Shuffle" }));
    await waitFor(() => expect(lastShuffle().page).toBe(1));
    expect(lastShuffle().seed).not.toBe(firstSeed);
  });

  it("goes back to the first page when the filters change", async () => {
    api.pick.mockResolvedValue({ total: 30, items: [owned, notOwned] });
    const user = userEvent.setup();
    renderPage();

    await screen.findByText("Kind Of Blue");
    await user.click(screen.getByRole("button", { name: "2" }));
    await waitFor(() => expect(lastShuffle().page).toBe(2));

    await openFilters(user);
    await user.click(screen.getByRole("button", { name: "Jazz (15)" }));
    await waitFor(() => expect(lastPick()[0]).toEqual({ ...NO_FILTERS, genres: ["Jazz"] }));
    expect(lastShuffle().page).toBe(1);
  });

  it("shows no pagination when a single page holds every record", async () => {
    renderPage();

    await screen.findByText("Kind Of Blue");
    expect(screen.queryByRole("button", { name: "2" })).not.toBeInTheDocument();
  });

  it.each([
    [false, "true"],
    [true, "false"],
  ])("filter groups start expanded unless on mobile (mobile=%s)", async (isMobile, expanded) => {
    mobileState.isMobile = isMobile;
    renderPage({ filters: {} });
    await openFilters();

    for (const title of ["Mood", "Era", "Genre", "Collection"]) {
      expect(await screen.findByRole("button", { name: title })).toHaveAttribute("aria-expanded", expanded);
    }
  });

  it("hides the collection filter when the user has a single collection", async () => {
    api.getOptions.mockResolvedValue({ ...mineOptions, collections: [collections[0]] });
    renderPage({ filters: {} });
    await openFilters();

    await screen.findByRole("button", { name: "Laid back (2)" });
    expect(screen.queryByRole("button", { name: "Collection" })).not.toBeInTheDocument();
  });

  it("refetches with the selected filters and can clear them", async () => {
    const user = userEvent.setup();
    renderPage();
    await openFilters(user);

    await user.click(await screen.findByRole("button", { name: "Laid back (12)" }));
    await user.click(screen.getByRole("button", { name: "1970s (20)" }));

    await waitFor(() => expect(lastPick()[0]).toEqual({ ...NO_FILTERS, moods: ["laid_back"], eras: [1970] }));

    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    expect(screen.queryByRole("button", { name: "Clear filters" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Laid back (12)" })).toHaveAttribute("aria-pressed", "false");
  });

  it("counts the filters chosen, sums them up on the page and clears them from there", async () => {
    const user = userEvent.setup();
    renderPage();
    await openFilters(user);
    await user.click(screen.getByRole("button", { name: "Laid back (12)" }));
    await user.click(screen.getByRole("button", { name: "Jazz (15)" }));
    await user.click(await screen.findByRole("button", { name: "See 2 records" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    expect(screen.getByRole("button", { name: "Filters (2)" })).toBeInTheDocument();
    expect(screen.getByText("Laid back, Jazz")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    expect(screen.getByRole("button", { name: "Filters" })).toBeInTheDocument();
    await waitFor(() => expect(lastPick()[0]).toEqual(NO_FILTERS));
  });

  it("keeps the filters open while the side changes, even towards an empty one", async () => {
    api.getOptions.mockImplementation(async (source: SpinningNowSource) =>
      source.scope === "mine"
        ? { total_albums: 0, moods: [], eras: [], genres: [], collections: [] }
        : communityOptions
    );
    const user = userEvent.setup();
    renderPage();
    await openFilters(user);

    await user.click(screen.getByRole("button", { name: "My collections" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Mood" })).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "From all community" }));

    expect(await screen.findByRole("button", { name: "Mood" })).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Filters" })).toBeInTheDocument();
  });

  it("opens the player on a record the user has, without offering to add it", async () => {
    const user = userEvent.setup();
    renderPage();

    await user.click(await screen.findByRole("button", { name: "Play Uprising by Bob Marley" }));

    expect(screen.getByTestId("playback")).toHaveTextContent("Bob Marley - Uprising");
    expect(screen.queryByRole("button", { name: "Add this record" })).not.toBeInTheDocument();
  });

  it("offers to add a record of the community the user does not have", async () => {
    const user = userEvent.setup();
    renderPage();

    await user.click(await screen.findByRole("button", { name: "Play Kind Of Blue by Miles Davis" }));
    await user.click(screen.getByRole("button", { name: "Add this record" }));

    expect(addRecord.openAddRecord).toHaveBeenCalledWith({ initialQuery: "Miles Davis - Kind Of Blue" });
    expect(screen.queryByTestId("playback")).not.toBeInTheDocument();
  });

  it("'Surprise me' picks one record of the current side and opens the player", async () => {
    const user = userEvent.setup();
    renderPage();

    await user.click(await screen.findByRole("button", { name: "Surprise me" }));

    await waitFor(() => expect(screen.getByTestId("playback")).toBeInTheDocument());
    expect(api.pick).toHaveBeenLastCalledWith(NO_FILTERS, COMMUNITY, 1);
  });

  it("'Surprise me' explains when nothing matches", async () => {
    const user = userEvent.setup();
    renderPage();
    await screen.findByText("Uprising");
    api.pick.mockResolvedValueOnce({ total: 0, items: [] });

    await user.click(screen.getByRole("button", { name: "Surprise me" }));

    expect(await screen.findByText("Nothing matches these filters yet. Try removing one.")).toBeInTheDocument();
    expect(screen.queryByTestId("playback")).not.toBeInTheDocument();
  });

  it("says when no record matches the filters", async () => {
    api.pick.mockResolvedValue({ total: 0, items: [] });
    renderPage();

    expect(await screen.findByText("No record matches these filters.")).toBeInTheDocument();
  });

  it("shows the community to a user without records, with an invitation to add theirs", async () => {
    api.getOptions.mockImplementation(async (source: SpinningNowSource) =>
      source.scope === "mine"
        ? { total_albums: 0, moods: [], eras: [], genres: [], collections: [] }
        : { ...communityOptions, collections: [] }
    );
    const user = userEvent.setup();
    renderPage();

    expect(await screen.findByText("Kind Of Blue")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Add your first vinyls" }));
    expect(addRecord.openAddRecord).toHaveBeenCalled();

    await openFilters(user);
    await user.click(screen.getByRole("button", { name: "My collection" }));
    expect(await screen.findByText(/No records in your collections yet/)).toBeInTheDocument();
    expect(api.pick.mock.calls.some(([, source]) => source.scope === "mine")).toBe(false);
  });

  it("says when the community has nothing to suggest", async () => {
    api.getOptions.mockResolvedValue({ ...communityOptions, total_albums: 0, moods: [], eras: [], genres: [] });
    renderPage();

    expect(await screen.findByText("The community has no record to suggest yet.")).toBeInTheDocument();
    expect(api.pick).not.toHaveBeenCalled();
  });

  it("explains missing filters while records are not analysed yet, and still picks records", async () => {
    api.getOptions.mockResolvedValue({ total_albums: 1, moods: [], eras: [], genres: [], collections: [] });
    const user = userEvent.setup();
    renderPage();
    await openFilters(user);

    expect(
      await screen.findByText("Moods, eras and genres show up once your records have been analysed.")
    ).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Mood" })).not.toBeInTheDocument();
    expect(await screen.findByText("Uprising")).toBeInTheDocument();

    await closeFilters(user);
    await user.click(screen.getByRole("button", { name: "Surprise me" }));
    await waitFor(() => expect(screen.getByTestId("playback")).toBeInTheDocument());
  });

  it("does not show the analysis hint when filters are available", async () => {
    renderPage();
    await openFilters();

    await screen.findByRole("button", { name: "Laid back (12)" });
    expect(screen.queryByText(/show up once your records have been analysed/)).not.toBeInTheDocument();
  });

  it("shows an error message when options cannot be loaded", async () => {
    api.getOptions.mockRejectedValue(new Error("down"));
    renderPage();

    expect(await screen.findByText("Spinning now is unavailable right now. Please try again later.")).toBeInTheDocument();
  });
});

describe("SpinningNow opened from the Dashboard stats", () => {
  it("starts on the user's own records with the filters it was given", async () => {
    renderPage({ filters: { eras: [1970] } });

    await waitFor(() => expect(api.pick).toHaveBeenCalled());
    expect(api.getOptions).toHaveBeenCalledWith(MINE);
    expect(api.pick.mock.calls[0][0]).toEqual({ ...NO_FILTERS, eras: [1970] });
    expect(api.pick.mock.calls[0][1]).toEqual(MINE);
    // The page says which filters apply without opening them
    expect(screen.getByText("1970s")).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Filters (1)" })).toBeInTheDocument();
    await openFilters();
    expect(screen.getByRole("button", { name: "My collections" })).toHaveAttribute("aria-pressed", "true");
  });
});
