import { logger } from "@utils/logger";
import { Link as RouterLink, useParams } from "react-router-dom";
import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import {
  collectionApiService,
  type CollectionDetailResponse,
  type PaginatedRecordsResponse,
  type PaginatedArtistsResponse,
  type CollectionAlbumResponse,
  type CollectionArtistResponse,
} from "@services/CollectionApiService";
import { externalReferenceApiService } from "@services/ExternalReferenceService";
import {
  type WishlistItemResponse,
  type WishlistPressing,
  type PaginatedWishlistResponse,
} from "@models/IExternalReference";
import MoveToCollectionDialog, { type WantedRecord } from "@components/Collections/MoveToCollectionDialog";
import type { SortOrder } from "@models/Collection";
import PageSizeSelect from "@components/Collections/PageSizeSelect";
import { mediaGridLayout, type GridLayout } from "@components/Collections/collectionGridLayout";
import { listSelectSx } from "@components/Collections/listSelectStyles";
import { useGridLayout } from "@hooks/useGridLayout";
import { useListPage } from "@hooks/useListPage";
import { RECORDS_PAGE_SIZE_KEY, usePageSizePreference } from "@hooks/usePageSizePreference";
import { RECORDS_PAGE_SIZES, fullRowsPageSize } from "@utils/pageSize";
import { useWishlist } from "@hooks/useWishlist";
import { useLastPageWhenEmpty } from "@hooks/useLastPageWhenEmpty";
import {
  Typography,
  Box,
  FormControl,
  InputLabel,
  Select,
  MenuItem,
  SelectChangeEvent,
  TextField,
  InputAdornment,
  IconButton,
  Button,
  Snackbar,
  Alert,
} from "@mui/material";
import LibraryAddIcon from "@mui/icons-material/LibraryAdd";
import { useAddRecord } from "@contexts/AddRecordContext";
import { useEffect, useState, useMemo, useRef } from "react";
import useDetectMobile from "@hooks/useDetectMobile";
import { useDocumentTitle } from "@hooks/useDocumentTitle";
import { useUserContext } from "@contexts/UserContext";
import { useDebounce } from "@hooks/useDebounce";
import SearchIcon from "@mui/icons-material/Search";
import ClearIcon from "@mui/icons-material/Clear";
import PlaybackModal, { PlaybackItem } from "@components/Modals/PlaybackModal";
import { groupIntoRecords, toRecordCard, withoutPressing, type RecordCard } from "@utils/collectionRecords";
import { queryKeys } from "@utils/queryKeys";
import { parseCollectionId, retryCollection, unavailableReason } from "@utils/collectionAvailability";
import { COMMUNITY_COLLECTIONS_URL } from "@utils/GlobalUrls";
import ConfirmDeleteDialog from "@components/Collections/ConfirmDeleteDialog";
import CollectionTabs from "@components/Collections/CollectionTabs";
import CollectionExportMenu from "@components/Collections/CollectionExportMenu";
import BackToCollectionsButton from "@components/Collections/BackToCollectionsButton";
import CollectionUnavailable from "@components/Collections/CollectionUnavailable";
import ShareCollectionButton from "@components/Collections/ShareCollectionButton";
import CollectionReportMenu from "@components/Collections/CollectionReportMenu";
import { canReportCollection } from "@components/Collections/collectionReportRules";
import CollectionItemGrid from "@components/Collections/CollectionItemGrid";
import WishlistTabContent from "@components/Collections/WishlistTabContent";
import LoadingCenter from "@components/UI/LoadingCenter";
import EmptyState from "@components/UI/EmptyState";
import VinylSpinner from "@components/UI/VinylSpinner";
import { useTranslation } from "react-i18next";
import { formatLocale } from "@utils/i18n";
import { shortUsername } from "@utils/GlobalUtils";

interface TabPanelProps {
  children?: React.ReactNode;
  index: number;
  value: number;
}

interface PlayableItem {
  external_id?: string;
  external_album_id?: string;
  external_artist_id?: string;
  title?: string;
  name?: string;
  artist_name?: string;
  image_url?: string;
  id?: number;
  // Collection albums: the work it stands for, with all its pressings
  record?: RecordCard["record"];
  // Wishlist albums: the wanted pressings of the work
  pressings?: WishlistPressing[];
}

function TabPanel(props: TabPanelProps) {
  const { children, value, index, ...other } = props;

  return (
    <div
      role="tabpanel"
      hidden={value !== index}
      id={`collection-tabpanel-${index}`}
      aria-labelledby={`collection-tab-${index}`}
      {...other}
    >
      {value === index && <Box sx={{ px: TAB_PANEL_SIDE_PADDING, py: 3 }}>{children}</Box>}
    </div>
  );
}

// Theme spacing on the sides of the cards of a tab, left out of the width measured for them. Small: a
// 14" laptop holds 4 cards with it, the menu open.
const TAB_PANEL_SIDE_PADDING = 1;

const TAB = {
  ALBUMS: 0,
  ARTISTS: 1,
  WISHLIST: 2,
} as const;

/** Measures the room for the cards, then shows the collection: its page size depends on the cards per row */
export default function CollectionDetails() {
  const { isMobile } = useDetectMobile();
  const { rulerRef, layout } = useGridLayout(mediaGridLayout);

  return (
    <Box
      sx={{
        padding: isMobile ? "16px" : "32px",
        maxWidth: isMobile ? "100%" : "1500px",
        // Never wider than the page area: a fixed minimum overflowed (and was cut) next to the side menu
        minWidth: 0,
        boxSizing: "border-box",
        margin: isMobile ? "0" : "0 auto",
        width: "100%",
      }}
    >
      <Box aria-hidden sx={{ px: TAB_PANEL_SIDE_PADDING }}>
        <div ref={rulerRef} />
      </Box>
      {layout && <CollectionContent layout={layout} />}
    </Box>
  );
}

function CollectionContent({ layout }: { layout: GridLayout }) {
  const { id } = useParams<{ id: string }>();
  const { t } = useTranslation("collections");
  const collectionId = parseCollectionId(id) ?? 0;
  const { isMobile } = useDetectMobile();
  const { currentUser, isUserLoggedIn } = useUserContext();
  const queryClient = useQueryClient();

  const { openAddRecord } = useAddRecord();

  // Tab state
  const [tabValue, setTabValue] = useState(0);

  // Sort order state
  const [sortOrder, setSortOrder] = useState<SortOrder>("newest");
  // An artist has no album to sort by: that order, chosen in another tab, is by name here
  const artistsSort: SortOrder = sortOrder === "title" ? "artist" : sortOrder;

  // Search state
  const [searchTerm, setSearchTerm] = useState<string>("");
  const [debouncedSearchTerm, setDebouncedSearchTerm] = useState<string>("");
  const searchInputRef = useRef<HTMLInputElement>(null);

  // Pagination states
  const [pageSize, setPageSize] = usePageSizePreference(RECORDS_PAGE_SIZE_KEY, RECORDS_PAGE_SIZES);
  const limit = fullRowsPageSize(pageSize, layout.columns);
  const [albumsPage, setAlbumsPage] = useListPage(limit);
  const [artistsPage, setArtistsPage] = useListPage(limit);
  const [wishlistPage, setWishlistPage] = useListPage(limit);

  // Modal states
  const [playbackModalOpen, setPlaybackModalOpen] = useState(false);
  const [selectedPlaybackItem, setSelectedPlaybackItem] =
    useState<PlaybackItem | null>(null);
  const [deleteAlbumModalOpen, setDeleteAlbumModalOpen] = useState(false);
  const [deleteArtistModalOpen, setDeleteArtistModalOpen] = useState(false);
  const [deleteWishlistModalOpen, setDeleteWishlistModalOpen] = useState(false);
  const [itemToDelete, setItemToDelete] = useState<{
    id: number;
    type: "album" | "artist";
    title: string;
  } | null>(null);
  // « Got it »: the wanted pressing being moved to a collection, and the message once moved
  const [wantedToMove, setWantedToMove] = useState<WantedRecord | null>(null);
  const [movedMessage, setMovedMessage] = useState<string | null>(null);
  const [wishlistItemToDelete, setWishlistItemToDelete] =
    useState<WishlistItemResponse | null>(null);

  // Collection details query
  const {
    data: collectionDetails,
    isLoading: isLoadingDetails,
    error: detailsError,
  } = useQuery<CollectionDetailResponse>({
    queryKey: queryKeys.collections.detail(collectionId),
    queryFn: () => collectionApiService.getCollectionDetails(collectionId),
    enabled: !!collectionId,
    retry: retryCollection,
  });

  // Works paginated query: the pressings of one record are a single card
  const {
    data: albumsData,
    isLoading: isLoadingAlbums,
    error: albumsError,
  } = useQuery<PaginatedRecordsResponse>({
    queryKey: queryKeys.collections.recordsPage(collectionId, albumsPage, limit, sortOrder),
    queryFn: () =>
      collectionApiService.getCollectionRecordsPaginated(
        collectionId,
        albumsPage,
        limit,
        sortOrder
      ),
    enabled: !!collectionId && tabValue === TAB.ALBUMS,
  });
  const recordCards = useMemo(() => albumsData?.items.map(toRecordCard) ?? [], [albumsData]);

  // Removing the last record of a page leaves it empty: show the last page that still exists instead
  useLastPageWhenEmpty(albumsPage, setAlbumsPage, albumsData?.items.length, albumsData?.total_pages);

  // Artists paginated query
  const {
    data: artistsData,
    isLoading: isLoadingArtists,
    error: artistsError,
  } = useQuery<PaginatedArtistsResponse>({
    queryKey: queryKeys.collections.artistsPage(collectionId, artistsPage, limit, artistsSort),
    queryFn: () =>
      collectionApiService.getCollectionArtistsPaginated(
        collectionId,
        artistsPage,
        limit,
        artistsSort
      ),
    enabled: !!collectionId && tabValue === TAB.ARTISTS,
  });

  // Same for the artists: the page left behind by the removal of its last artist shows nothing
  useLastPageWhenEmpty(artistsPage, setArtistsPage, artistsData?.items.length, artistsData?.total_pages);

  // Wishlist query - load collection owner's wishlist with pagination (public)
  const shouldLoadWishlist = tabValue === TAB.WISHLIST && !!collectionDetails?.owner_uuid;
  const ownerUuid = collectionDetails?.owner_uuid != null ? collectionDetails.owner_uuid : undefined;

  const wishlistSearch = tabValue === TAB.WISHLIST && debouncedSearchTerm.length >= 2 ? debouncedSearchTerm : undefined;

  const {
    wishlistItems: ownerWishlistItems,
    totalPages: wishlistTotalPages,
    total: wishlistTotal,
    wishlistLoading: isLoadingWishlist,
  } = useWishlist(wishlistPage, limit, shouldLoadWishlist, ownerUuid, sortOrder, wishlistSearch);

  // Whatever emptied the last page of the wishlist (a removal, or a move to a collection from the
  // pressings dialog), the page left behind shows nothing: go back to the last page that still exists
  useLastPageWhenEmpty(
    wishlistPage,
    setWishlistPage,
    shouldLoadWishlist && !isLoadingWishlist ? ownerWishlistItems.length : undefined,
    wishlistTotalPages
  );

  // Search query with debounced term (albums and artists only — wishlist uses server-side search)
  const searchType = tabValue === TAB.ALBUMS ? "album" : "artist";
  const {
    data: searchResults,
    isLoading: isLoadingSearch,
    refetch: refetchSearch,
  } = useQuery({
    queryKey: queryKeys.collections.searchQuery(collectionId, debouncedSearchTerm, searchType),
    queryFn: () =>
      collectionApiService.searchCollectionItems(collectionId, debouncedSearchTerm, searchType),
    enabled:
      !!debouncedSearchTerm.trim() &&
      debouncedSearchTerm.length >= 2 &&
      !!collectionId &&
      tabValue !== TAB.WISHLIST,
  });

  // Search results are grouped into works too, like the collection grid
  const searchRecordCards = useMemo(
    () => groupIntoRecords(searchResults?.albums ?? []).map(toRecordCard),
    [searchResults]
  );

  // Convert WishlistItemListResponse to WishlistItemResponse for compatibility
  const wishlistItemsAsResponse: WishlistItemResponse[] = useMemo(() => {
    return ownerWishlistItems.map((item) => ({
      id: item.id,
      external_id: item.external_id,
      entity_type_id: item.entity_type === "album" ? 1 : 2,
      external_source_id: 0,
      title: item.title,
      image_url: item.image_url || "",
      created_at: item.created_at,
      entity_type: item.entity_type,
      source: "",
      pressings_count: item.pressings_count,
      pressings: item.pressings,
    }));
  }, [ownerWishlistItems]);

  const removeAlbumMutation = useMutation({
    mutationFn: (albumId: number) =>
      collectionApiService.removeAlbumFromCollection(collectionId, albumId),
    onSuccess: (_data, albumId) => {
      // The card leaves at once, without waiting for the refetch below, which may be slow or fail
      queryClient.setQueriesData<PaginatedRecordsResponse>(
        { queryKey: queryKeys.collections.records(collectionId) },
        (old) => (old ? withoutPressing(old, albumId) : old)
      );
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.detail(collectionId) });
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.albums(collectionId) });
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.search(collectionId) });
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.all() });
    },
  });

  const removeArtistMutation = useMutation({
    mutationFn: (artistId: number) =>
      collectionApiService.removeArtistFromCollection(collectionId, artistId),
    onSuccess: (_data, artistId) => {
      queryClient.setQueryData<PaginatedArtistsResponse>(
        queryKeys.collections.artistsPage(collectionId, artistsPage, limit, artistsSort),
        (old) =>
          old
            ? { ...old, items: old.items.filter((item) => item.id !== artistId), total: Math.max(0, old.total - 1) }
            : old
      );
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.detail(collectionId) });
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.artists(collectionId) });
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.search(collectionId) });
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.all() });
    },
  });

  const removeWishlistItemMutation = useMutation({
    mutationFn: (wishlistId: number) =>
      externalReferenceApiService.removeFromWishlist(wishlistId),
    onSuccess: (_data, wishlistId) => {
      queryClient.setQueriesData<PaginatedWishlistResponse>(
        { queryKey: queryKeys.wishlist.all() },
        (old) => {
          if (!old) return old;
          const hadItem = old.items.some((item) => item.id === wishlistId);
          return {
            ...old,
            items: old.items.filter((item) => item.id !== wishlistId),
            total: hadItem ? Math.max(0, old.total - 1) : old.total,
          };
        }
      );
      // Avoid empty page after last-item deletion: go back to the previous page
      if (ownerWishlistItems.length === 1 && wishlistPage > 1) {
        setWishlistPage(wishlistPage - 1);
      }
      void queryClient.invalidateQueries({ queryKey: queryKeys.collections.detail(collectionId) });
      void queryClient.invalidateQueries({ queryKey: queryKeys.wishlist.all() });
    },
  });

  const handleTabChange = (_event: React.SyntheticEvent, newValue: number) => {
    // If user is not logged in and tries to access wishlist tab (index 2), redirect to albums tab
    if (newValue === 2 && !isUserLoggedIn) {
      setTabValue(0);
    } else {
      setTabValue(newValue);
    }
  };

  const handleSortOrderChange = (event: SelectChangeEvent<SortOrder>) => {
    setSortOrder(event.target.value as SortOrder);
    setAlbumsPage(1);
    setArtistsPage(1);
    setWishlistPage(1);
  };

  const handleSearchTermChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const value = e.target.value;
    setSearchTerm(value);
  };

  useDebounce(() => {
    setDebouncedSearchTerm(searchTerm);
    if (tabValue === TAB.WISHLIST) setWishlistPage(1);
  }, 500, [searchTerm]);

  const handleSearch = () => {
    if (searchTerm.trim() && searchTerm.length >= 2 && tabValue !== TAB.WISHLIST) {
      void refetchSearch();
    }
  };

  const clearSearch = () => {
    setSearchTerm("");
    setDebouncedSearchTerm("");
  };

  // The cross empties the search at once, the grid of the tab comes back
  const handleClearSearch = () => {
    clearSearch();
    if (tabValue === TAB.WISHLIST) setWishlistPage(1);
    searchInputRef.current?.focus();
  };

  useEffect(clearSearch, [tabValue]);

  const getSearchPlaceholder = () => {
    switch (tabValue) {
      case 0:
        return t("details.searchAlbum");
      case 1:
        return t("details.searchArtist");
      case 2:
        return t("details.searchBoth");
      default:
        return "Search";
    }
  };

  const handlePlayClick = (item: PlayableItem, type: "album" | "artist") => {
    // For wishlist items, use external_id directly
    // For collection items, use external_album_id or external_artist_id
    const externalId =
      item.external_id ||
      (type === "album" ? item.external_album_id : item.external_artist_id);

    // Validate external ID
    if (!externalId || externalId.trim() === "") {
      logger.warn(`Invalid external ID for ${type}:`, externalId, item);
      return;
    }

    // Validate that external ID is numeric
    if (!/^\d+$/.test(externalId)) {
      logger.warn(`Non-numeric external ID for ${type}:`, externalId, item);
      return;
    }

    const playbackItem: PlaybackItem = {
      id: externalId,
      title: item.title || item.name || "",
      artist: type === "album" ? item.artist_name || "" : "",
      image_url: item.image_url || "",
      itemType: type,
      internalId: type === "album" ? item.id?.toString() : undefined,
      pressings: type === "album" ? item.record?.pressings : undefined,
      wantedPressings: type === "album" ? item.pressings : undefined,
    };

    setSelectedPlaybackItem(playbackItem);
    setPlaybackModalOpen(true);
  };

  const handleClosePlaybackModal = () => {
    setPlaybackModalOpen(false);
    setSelectedPlaybackItem(null);
  };

  const handleDeleteAlbum = (album: CollectionAlbumResponse) => {
    setItemToDelete({ id: album.id, type: "album", title: album.title });
    setDeleteAlbumModalOpen(true);
  };

  const deleteFromCard = (item: CollectionAlbumResponse | CollectionArtistResponse) =>
    handleDeleteAlbum(item as RecordCard);
  // A card standing for several pressings has no delete: they are removed one by one from its modal
  const isSinglePressing = (item: CollectionAlbumResponse | CollectionArtistResponse) =>
    ((item as RecordCard).record?.pressings_count ?? 1) === 1;

  const handleDeleteArtist = (artist: CollectionArtistResponse) => {
    setItemToDelete({ id: artist.id, type: "artist", title: artist.title });
    setDeleteArtistModalOpen(true);
  };

  const confirmDeleteAlbum = () => {
    if (itemToDelete && itemToDelete.type === "album") {
      removeAlbumMutation.mutate(itemToDelete.id);
      setDeleteAlbumModalOpen(false);
      setItemToDelete(null);
    }
  };

  const confirmDeleteArtist = () => {
    if (itemToDelete && itemToDelete.type === "artist") {
      removeArtistMutation.mutate(itemToDelete.id);
      setDeleteArtistModalOpen(false);
      setItemToDelete(null);
    }
  };

  const closeDeleteModals = () => {
    setDeleteAlbumModalOpen(false);
    setDeleteArtistModalOpen(false);
    setDeleteWishlistModalOpen(false);
    setItemToDelete(null);
    setWishlistItemToDelete(null);
  };

  const handleDeleteWishlistItem = (item: WishlistItemResponse) => {
    setWishlistItemToDelete(item);
    setDeleteWishlistModalOpen(true);
  };

  /** A wanted pressing of a several-pressing card: removed through the same confirmation */
  const handleDeleteWantedPressing = (pressing: WishlistPressing) =>
    handleDeleteWishlistItem({
      id: pressing.id,
      external_id: pressing.external_id,
      title: pressing.title,
      image_url: pressing.image_url ?? "",
      created_at: pressing.created_at,
      entity_type: "album",
      source: "",
    });

  const confirmDeleteWishlistItem = () => {
    if (wishlistItemToDelete) {
      removeWishlistItemMutation.mutate(wishlistItemToDelete.id);
      setDeleteWishlistModalOpen(false);
      setWishlistItemToDelete(null);
    }
  };

  // The order and the page size stay in place while a page loads; a list known to be empty has none
  const showsListOptions =
    tabValue === TAB.WISHLIST ||
    (tabValue === TAB.ALBUMS ? albumsData?.items.length !== 0 : artistsData?.items.length !== 0);
  // The search in the albums or the artists answers everything at once, without pages
  const isPaginated = tabValue === TAB.WISHLIST || debouncedSearchTerm.trim().length < 2;

  useDocumentTitle(
    collectionDetails?.name ? t("details.metaTitle", { name: collectionDetails.name }) : null
  );

  if (isLoadingDetails) {
    return <LoadingCenter />;
  }

  if (!collectionId || detailsError) {
    return (
      <CollectionUnavailable reason={collectionId ? unavailableReason(detailsError) : "gone"}>
        <Button component={RouterLink} to={COMMUNITY_COLLECTIONS_URL} variant="contained">
          {t("details.browseCommunity")}
        </Button>
      </CollectionUnavailable>
    );
  }

  if (!collectionDetails) {
    return <LoadingCenter />;
  }

  // Both ids are needed: two missing ones must not read as the same person
  const isOwner = !!currentUser?.user_uuid && currentUser.user_uuid === collectionDetails.owner?.user_uuid;
  const canReport = canReportCollection({
    isLoggedIn: !!isUserLoggedIn,
    currentUserUuid: currentUser?.user_uuid,
    ownerUuid: collectionDetails.owner?.user_uuid,
    isPublic: collectionDetails.is_public,
  });

  return (
    <>
      <Box sx={{ display: "flex", flexDirection: "column", justifyContent: "flex-start", alignItems: "flex-start" }}>
        <BackToCollectionsButton isOwner={isOwner} />
        <Box sx={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 1 }}>
          <Typography
            variant="h4"
            component="h1"
            gutterBottom
            sx={{ color: "primary.main" }}
          >
            {collectionDetails.name || "Collection"}
          </Typography>
          {canReport && (
            <CollectionReportMenu
              collectionId={collectionId}
              collectionName={collectionDetails.name}
              ownerUuid={collectionDetails.owner?.user_uuid}
              ownerUsername={collectionDetails.owner?.username}
            />
          )}
        </Box>
        <Typography variant="body1" sx={{ color: "text.secondary", marginBottom: "16px" }}>
          {collectionDetails.description || t("details.noDescription")}
        </Typography>
        <Box
          sx={{
            // Room above the search field, whose label sits on its border
            mb: 3,
            width: "100%",
            display: "flex",
            flexWrap: "wrap",
            alignItems: "center",
            columnGap: 2,
            rowGap: 1,
          }}
        >
          {isOwner && <CollectionExportMenu collectionId={collectionId} />}
          <ShareCollectionButton
            variant="text"
            shareToken={collectionDetails.share_token}
            name={collectionDetails.name}
            ownerUsername={collectionDetails.owner?.username}
            isPublic={collectionDetails.is_public}
          />
          {isOwner && (
            <Button
              variant="text"
              size="small"
              startIcon={<LibraryAddIcon fontSize="small" />}
              onClick={() => openAddRecord({ presetCollectionId: collectionId })}
              // Same look as the "Export to" button next to it
              sx={{ minHeight: 30, paddingY: 0.25, paddingX: 1, lineHeight: 1.2, textTransform: "none", whiteSpace: "nowrap" }}
            >
              {t("details.addRecords")}
            </Button>
          )}

          <Typography variant="body2" sx={{ color: "text.secondary" }}>
            {t("details.createdOn", {
              date: collectionDetails.created_at
                ? new Date(collectionDetails.created_at).toLocaleDateString(formatLocale())
                : t("details.unknownDate"),
            })}
            {collectionDetails.owner && t("item.byOwner", { name: shortUsername(collectionDetails.owner.username) })}
          </Typography>
        </Box>

        {/* Sort order dropdown and search bar */}
        <Box
          sx={{
            mb: 1,
            display: "flex",
            flexDirection: isMobile ? "column" : "row",
            gap: 2,
            justifyContent: "space-between",
          }}
        >
          <Box sx={{ display: "flex", flexDirection: "column", gap: 1 }}>
            <TextField
              sx={{ width: isMobile ? "320px" : "400px" }}
              label={t(isOwner ? "details.searchInMine" : "details.searchInThis", { what: getSearchPlaceholder() })}
              variant="outlined"
              value={searchTerm}
              onChange={handleSearchTermChange}
              onKeyDown={(e) => e.key === "Enter" && handleSearch()}
              disabled={isLoadingSearch}
              inputRef={searchInputRef}
              slotProps={{
                input: {
                  endAdornment: (
                    <InputAdornment position="end">
                      {searchTerm && (
                        <IconButton
                          aria-label={t("details.clearSearch")}
                          size="small"
                          edge="end"
                          onClick={handleClearSearch}
                          sx={{ color: "text.secondary", mr: 0.5 }}
                        >
                          <ClearIcon fontSize="small" />
                        </IconButton>
                      )}
                      {isLoadingSearch ? (
                        <VinylSpinner size={24} />
                      ) : (
                        <SearchIcon
                          sx={{
                            color: "text.secondary",
                            cursor: "pointer",
                          }}
                          onClick={handleSearch}
                        />
                      )}
                    </InputAdornment>
                  ),
                },
              }}
            />
          </Box>

          <Box
            sx={{
              display: "flex",
              flexDirection: isMobile ? "column" : "row",
              gap: 2,
              alignItems: isMobile ? "stretch" : "center",
              justifyContent: "flex-end",
            }}
          >
            {showsListOptions && (
              <Box sx={{ display: "flex", gap: 2, width: isMobile ? 320 : "auto" }}>
                <FormControl sx={isMobile ? { flexGrow: 1, minWidth: 0 } : { width: 190 }}>
                  <InputLabel id="collection-sort-label" sx={{ color: "text.secondary" }}>
                    {t("details.sortOrder")}
                  </InputLabel>
                  <Select
                    id="collection-sort"
                    labelId="collection-sort-label"
                    value={tabValue === TAB.ARTISTS ? artistsSort : sortOrder}
                    label={t("details.sortOrder")}
                    onChange={handleSortOrderChange}
                    sx={listSelectSx}
                  >
                    <MenuItem value="newest">{t("details.newest")}</MenuItem>
                    <MenuItem value="oldest">{t("details.oldest")}</MenuItem>
                    <MenuItem value="artist">
                      {t(tabValue === TAB.ARTISTS ? "details.sortByName" : "details.sortByArtist")}
                    </MenuItem>
                    {tabValue !== TAB.ARTISTS && <MenuItem value="title">{t("details.sortByAlbum")}</MenuItem>}
                  </Select>
                </FormControl>
                {isPaginated && (
                  <PageSizeSelect
                    sizes={RECORDS_PAGE_SIZES}
                    value={pageSize}
                    columns={layout.columns}
                    onChange={setPageSize}
                  />
                )}
              </Box>
            )}
          </Box>
        </Box>
      </Box>

      <CollectionTabs
        value={tabValue}
        onChange={handleTabChange}
        isUserLoggedIn={isUserLoggedIn}
      />

      {/* Contenu normal */}
      <Box sx={{ mt: 3 }}>
        <TabPanel value={tabValue} index={TAB.ALBUMS}>
          {isLoadingSearch ? (
            <LoadingCenter />
          ) : searchTerm.trim() && searchTerm.length < 2 ? (
            <EmptyState message={t("wishlist.minChars")} />
          ) : searchResults && debouncedSearchTerm.trim() ? (
            searchResults.albums.length === 0 ? (
              <EmptyState message={t("details.noAlbumMatch", { term: debouncedSearchTerm })} />
            ) : (
              <>
                <Typography variant="h6" sx={{ mb: 2, color: "primary.main" }}>
                  {t("details.albumResults", { term: debouncedSearchTerm, count: searchRecordCards.length })}
                </Typography>
                <CollectionItemGrid
                  items={searchRecordCards}
                  layout={layout}
                  itemType="album"
                  onPlay={(item) => handlePlayClick(item as RecordCard, "album")}
                  onDelete={isOwner ? deleteFromCard : undefined}
                  canDelete={isSinglePressing}
                  imageSize={{ w: 300, h: 300, q: 75 }}
                />
              </>
            )
          ) : isLoadingAlbums ? (
            <LoadingCenter />
          ) : !isLoadingAlbums && albumsError ? (
            <Typography variant="h6" color="error">
              {t("details.albumsError")}
            </Typography>
          ) : albumsData?.items.length === 0 ? (
            <EmptyState message={t("details.noAlbums")} />
          ) : (
            <CollectionItemGrid
              items={recordCards}
              layout={layout}
              itemType="album"
              onPlay={(item) => handlePlayClick(item as RecordCard, "album")}
              onDelete={isOwner ? deleteFromCard : undefined}
              canDelete={isSinglePressing}
              imageSize={{ w: 500, h: 500, q: 85 }}
              totalPages={albumsData?.total_pages}
              page={albumsPage}
              onPageChange={setAlbumsPage}
              isMobile={isMobile}
            />
          )}
        </TabPanel>

        <TabPanel value={tabValue} index={TAB.ARTISTS}>
          {isLoadingSearch ? (
            <LoadingCenter />
          ) : searchTerm.trim() && searchTerm.length < 2 ? (
            <EmptyState message={t("wishlist.minChars")} />
          ) : searchResults && debouncedSearchTerm.trim() ? (
            searchResults.artists.length === 0 ? (
              <EmptyState message={t("details.noArtistMatch", { term: debouncedSearchTerm })} />
            ) : (
              <>
                <Typography variant="h6" sx={{ mb: 2, color: "primary.main" }}>
                  {t("details.artistResults", { term: debouncedSearchTerm, count: searchResults.artists.length })}
                </Typography>
                <CollectionItemGrid
                  items={searchResults.artists}
                  layout={layout}
                  itemType="artist"
                  onPlay={(item) => handlePlayClick(item as CollectionArtistResponse, "artist")}
                  onDelete={isOwner ? (item) => handleDeleteArtist(item as CollectionArtistResponse) : undefined}
                  imageSize={{ w: 300, h: 300, q: 75 }}
                />
              </>
            )
          ) : isLoadingArtists ? (
            <LoadingCenter />
          ) : !isLoadingArtists && artistsError ? (
            <Typography variant="h6" color="error">
              {t("details.artistsError")}
            </Typography>
          ) : artistsData?.items.length === 0 ? (
            <EmptyState message={t("details.noArtists")} />
          ) : (
            <CollectionItemGrid
              items={artistsData?.items ?? []}
              layout={layout}
              itemType="artist"
              onPlay={(item) => handlePlayClick(item as CollectionArtistResponse, "artist")}
              onDelete={isOwner ? (item) => handleDeleteArtist(item as CollectionArtistResponse) : undefined}
              imageSize={{ w: 500, h: 500, q: 85 }}
              totalPages={artistsData?.total_pages}
              page={artistsPage}
              onPageChange={setArtistsPage}
              isMobile={isMobile}
            />
          )}
        </TabPanel>

        <TabPanel value={tabValue} index={TAB.WISHLIST}>
          <WishlistTabContent
            isLoading={isLoadingWishlist}
            searchTerm={searchTerm}
            debouncedSearchTerm={debouncedSearchTerm}
            items={wishlistItemsAsResponse}
            layout={layout}
            total={wishlistTotal}
            totalPages={wishlistTotalPages}
            page={wishlistPage}
            onPageChange={setWishlistPage}
            onPlay={handlePlayClick}
            onDelete={isOwner ? handleDeleteWishlistItem : undefined}
            onGotIt={
              isOwner
                ? (item) =>
                    setWantedToMove({
                      id: item.id,
                      title: item.title,
                      entityType: item.entity_type === "artist" ? "artist" : "album",
                      pressing: item.pressings?.[0],
                    })
                : undefined
            }
          />
        </TabPanel>
      </Box>

      <PlaybackModal
        isOpen={playbackModalOpen}
        onClose={handleClosePlaybackModal}
        item={selectedPlaybackItem}
        context={tabValue === TAB.WISHLIST ? "wishlist" : "collection"}
        isOwner={isOwner}
        onRemovePressing={(pressing) => {
          handleClosePlaybackModal();
          handleDeleteAlbum(pressing);
        }}
        onMoveWanted={(pressing) => {
          handleClosePlaybackModal();
          setWantedToMove({ id: pressing.id, title: pressing.title, entityType: "album", pressing });
        }}
        onRemoveWanted={(pressing) => {
          handleClosePlaybackModal();
          handleDeleteWantedPressing(pressing);
        }}
      />

      <MoveToCollectionDialog
        record={wantedToMove}
        onClose={() => setWantedToMove(null)}
        onMoved={setMovedMessage}
      />
      <Snackbar
        open={movedMessage !== null}
        autoHideDuration={5000}
        onClose={() => setMovedMessage(null)}
        anchorOrigin={{ vertical: "bottom", horizontal: "center" }}
      >
        <Alert severity="success" onClose={() => setMovedMessage(null)} sx={{ width: "100%" }}>
          {movedMessage}
        </Alert>
      </Snackbar>

      <ConfirmDeleteDialog
        open={deleteAlbumModalOpen}
        title={t("details.removeAlbumTitle")}
        message={t("details.removeFromCollection", { title: itemToDelete?.title })}
        isPending={removeAlbumMutation.isPending}
        onConfirm={confirmDeleteAlbum}
        onClose={closeDeleteModals}
      />

      <ConfirmDeleteDialog
        open={deleteArtistModalOpen}
        title={t("details.removeArtistTitle")}
        message={t("details.removeFromCollection", { title: itemToDelete?.title })}
        isPending={removeArtistMutation.isPending}
        onConfirm={confirmDeleteArtist}
        onClose={closeDeleteModals}
      />

      <ConfirmDeleteDialog
        open={deleteWishlistModalOpen}
        title={t("details.removeWishlistTitle")}
        message={t("details.removeFromWishlist", { title: wishlistItemToDelete?.title })}
        isPending={removeWishlistItemMutation.isPending}
        onConfirm={confirmDeleteWishlistItem}
        onClose={closeDeleteModals}
      />
    </>
  );
}
