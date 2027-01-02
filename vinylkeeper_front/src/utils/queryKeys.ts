import type { SortOrder } from "@models/Collection";
import type { SpinningNowFilters, SpinningNowShuffle, SpinningNowSource } from "@models/ISpinningNow";

export const queryKeys = {
  collections: {
    all: () => ["collections"] as const,
    forUser: (userUuid: string | undefined) => ["collections", userUuid] as const,
    list: (userUuid: string | undefined, page: number, itemsPerPage?: number) => ["collections", userUuid, page, itemsPerPage] as const,
    detail: (id: number) => ["collectionDetails", id] as const,
    shared: (token: string) => ["sharedCollection", token] as const,
    sharedItems: (token: string, kind: string, page: number) => ["sharedCollection", token, kind, page] as const,
    public: {
      all: () => ["publicCollections"] as const,
      list: (page: number, itemsPerPage: number, sortBy: string) =>
        ["publicCollections", page, itemsPerPage, sortBy] as const,
    },
    albums: (id: number) => ["collectionAlbums", id] as const,
    // Under the albums prefix: whatever refreshes the albums of a collection refreshes its works too
    records: (id: number) => ["collectionAlbums", id, "records"] as const,
    recordsPage: (id: number, page: number, limit: number, sort: SortOrder) =>
      ["collectionAlbums", id, "records", page, limit, sort] as const,
    artists: (id: number) => ["collectionArtists", id] as const,
    artistsPage: (id: number, page: number, limit: number, sort: SortOrder) =>
      ["collectionArtists", id, page, limit, sort] as const,
    search: (id: number) => ["collectionSearch", id] as const,
    searchQuery: (id: number, term: string, searchType: string) => ["collectionSearch", id, term, searchType] as const,
  },
  places: {
    all: () => ["places"] as const,
    map: () => ["places-map"] as const,
    allByLocation: () => ["places-location"] as const,
    byLocation: (country: string | undefined, city: string | undefined) =>
      ["places-location", country, city] as const,
  },
  moderation: {
    all: () => ["moderation-requests"] as const,
    list: (page: number, limit: number) => ["moderation-requests", page, limit] as const,
    pending: () => ["pending-moderation-requests"] as const,
    pendingList: (page: number, limit: number) => ["pending-moderation-requests", page, limit] as const,
    stats: () => ["moderation-stats"] as const,
    placeReports: (status: string, page: number) => ["place-reports", status, page] as const,
    discogsUsage: () => ["discogs-usage"] as const,
    allPlaceReports: () => ["place-reports"] as const,
    collectionReports: (status: string, page: number) => ["collection-reports", status, page] as const,
    allCollectionReports: () => ["collection-reports"] as const,
    members: (search: string, page: number, limit: number) => ["admin-members", search, page, limit] as const,
    allMembers: () => ["admin-members"] as const,
    topMembers: () => ["admin-members", "top"] as const,
    userBlocks: () => ["user-blocks"] as const,
  },
  dashboard: {
    stats: () => ["dashboard-stats"] as const,
    // Under the stats key: what invalidates the stats refreshes the breakdowns too
    breakdown: (collectionId: number | null) => ["dashboard-stats", "breakdown", collectionId ?? "all"] as const,
    value: (scope: string | number) => ["dashboard-stats", "value", scope] as const,
  },
  spinningNow: {
    all: () => ["spinning-now"] as const,
    options: (source: SpinningNowSource) => ["spinning-now", "options", source] as const,
    pick: (filters: SpinningNowFilters, source: SpinningNowSource, shuffle: SpinningNowShuffle) =>
      ["spinning-now", "pick", filters, source, shuffle] as const,
  },
  metadata: {
    album: (id: string | undefined) => ["albumMetadata", id] as const,
    artist: (id: string | undefined) => ["artistMetadata", id] as const,
  },
  wishlist: {
    all: () => ["wishlist"] as const,
    forUser: (userUuid: string | undefined) => ["wishlist", userUuid] as const,
    forUserPage: (userUuid: string | undefined, page: number, itemsPerPage?: number, sortOrder?: string, search?: string) =>
      ["wishlist", userUuid, page, itemsPerPage, sortOrder, search] as const,
  },
  // A confirmation link is applied once per page view, even under StrictMode double effects
  confirmEmail: (token: string) => ["confirmEmail", token] as const,
  userSettings: {
    all: () => ["userSettings"] as const,
    forUser: (userUuid: string | undefined) => ["userSettings", userUuid] as const,
  },
  blockedMembers: (userUuid: string | undefined) => ["blockedMembers", userUuid] as const,
  ownedPressingsAll: () => ["ownedPressings"] as const,
  ownedPressings: (externalId: string) => ["ownedPressings", externalId] as const,
  discogsImport: {
    latest: (userUuid: string | undefined) => ["discogsImport", "latest", userUuid] as const,
    connection: (userUuid: string | undefined) => ["discogsImport", "connection", userUuid] as const,
    preview: (userUuid: string | undefined) => ["discogsImport", "preview", userUuid] as const,
  },
  search: {
    page: (query: string, isArtist: boolean, page: number, barcode = false) =>
      ["musicSearch", query, isArtist, page, barcode] as const,
  },
};
