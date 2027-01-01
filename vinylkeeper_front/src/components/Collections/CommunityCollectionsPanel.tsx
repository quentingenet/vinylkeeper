import { useEffect, useRef, useState } from "react";
import {
  Box,
  Fade,
  Typography,
  FormControl,
  InputLabel,
  Select,
  MenuItem,
  SelectChangeEvent,
} from "@mui/material";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  collectionApiService,
  type PaginatedCollectionListResponse,
  type CollectionListItemResponse,
} from "@services/CollectionApiService";
import CollectionItem from "@components/Collections/CollectionItem";
import CollectionGrid from "@components/Collections/CollectionGrid";
import CollectionsPagination from "@components/Collections/CollectionsPagination";
import LoadingCenter from "@components/UI/LoadingCenter";
import useDetectMobile from "@hooks/useDetectMobile";
import { useLocation, useNavigate, useSearchParams } from "react-router-dom";
import PageSizeSelect from "@components/Collections/PageSizeSelect";
import { COLLECTIONS_PAGE_SIZES, fullRowsPageSize } from "@utils/pageSize";
import { COLLECTIONS_PAGE_SIZE_KEY, usePageSizePreference } from "@hooks/usePageSizePreference";
import { queryKeys } from "@utils/queryKeys";
import { COLLECTIONS_PAGE_PARAM, COMMUNITY_SORT_PARAM } from "@utils/GlobalUrls";
import { deleteUrlPage, useUrlPage } from "@hooks/useUrlPage";
import { useLastPageWhenEmpty } from "@hooks/useLastPageWhenEmpty";
import { useTranslation } from "react-i18next";
import { blockedOwnerOf } from "@utils/collectionsBackTo";

type SortOption = "updated_at" | "likes_count" | "created_at";

const SORT_OPTIONS: readonly SortOption[] = ["likes_count", "updated_at", "created_at"];
const DEFAULT_SORT: SortOption = "likes_count";

const isSortOption = (value: string | null): value is SortOption =>
  SORT_OPTIONS.includes(value as SortOption);

/** How long the cards of a member just blocked take to fade out */
export const BLOCKED_FADE_MS = 600;

export default function CommunityCollectionsPanel({ columns }: { columns: number }) {
  const { t } = useTranslation("collections");
  const [pageSize, setPageSize] = usePageSizePreference(COLLECTIONS_PAGE_SIZE_KEY, COLLECTIONS_PAGE_SIZES);
  const itemsPerPage = fullRowsPageSize(pageSize, columns);
  const [page, setPage] = useUrlPage(COLLECTIONS_PAGE_PARAM, itemsPerPage);
  const [searchParams, setSearchParams] = useSearchParams();
  const sortParam = searchParams.get(COMMUNITY_SORT_PARAM);
  const sortBy: SortOption = isSortOption(sortParam) ? sortParam : DEFAULT_SORT;
  const { isMobile } = useDetectMobile();
  const navigate = useNavigate();
  const location = useLocation();
  const queryClient = useQueryClient();
  // A member just blocked from their collection: the cards cached from the last visit fade out,
  // then the list is fetched again without them
  const leavingOwner = blockedOwnerOf(location.state);
  const [fading, setFading] = useState(false);
  const [faded, setFaded] = useState(false);
  const leaveDone = useRef(false);

  const {
    data: publicCollectionsData,
    isLoading,
    error,
  } = useQuery<PaginatedCollectionListResponse>({
    queryKey: queryKeys.collections.public.list(page, itemsPerPage, sortBy),
    queryFn: () =>
      collectionApiService.getPublicCollections(page, itemsPerPage, sortBy),
    refetchOnWindowFocus: true,
    // Always refetch on mount to get latest data, except while cards fade out of the cached list
    refetchOnMount: leavingOwner ? false : "always",
    staleTime: 0, // Always consider data stale to allow immediate refetch after invalidation
  });

  const publicCollections: CollectionListItemResponse[] =
    publicCollectionsData?.items || [];
  const totalPages = publicCollectionsData?.total_pages || 0;
  const isLeaving = (collection: CollectionListItemResponse) =>
    leavingOwner !== null && collection.owner?.user_uuid === leavingOwner;
  const hasLeavingCards = publicCollections.some(isLeaving);

  useEffect(() => {
    if (!leavingOwner || isLoading || leaveDone.current) return;
    if (hasLeavingCards && !faded) {
      // After the first paint, so that the cards are seen leaving
      const frame = requestAnimationFrame(() => setFading(true));
      return () => cancelAnimationFrame(frame);
    }
    // The faded cards stay hidden until the list comes back without them
    leaveDone.current = true;
    void queryClient
      .invalidateQueries({ queryKey: queryKeys.collections.public.all() })
      .then(() => navigate(`${location.pathname}${location.search}`, { replace: true, state: null }));
  }, [leavingOwner, isLoading, hasLeavingCards, faded, queryClient, navigate, location.pathname, location.search]);

  // A page left empty (a member blocked, collections made private) goes back to the page before
  useLastPageWhenEmpty(page, setPage, publicCollectionsData?.items.length, publicCollectionsData?.total_pages);

  const handleSortChange = (event: SelectChangeEvent<SortOption>) => {
    const nextSort = event.target.value as SortOption;
    setSearchParams(
      (previous) => {
        const next = new URLSearchParams(previous);
        if (nextSort === DEFAULT_SORT) {
          next.delete(COMMUNITY_SORT_PARAM);
        } else {
          next.set(COMMUNITY_SORT_PARAM, nextSort);
        }
        // A new sort starts again at the first page
        deleteUrlPage(next, COLLECTIONS_PAGE_PARAM);
        return next;
      },
      { replace: true }
    );
  };

  if (isLoading) {
    return <LoadingCenter />;
  }

  if (error) {
    return (
      <Box>
        <Typography variant="h6" sx={{ color: "white" }}>
          {t("community.loadError")}
        </Typography>
      </Box>
    );
  }

  return (
    <Box sx={{ width: "100%" }}>
      <Box
        sx={{
          display: "flex",
          flexDirection: isMobile ? "column" : "row",
          justifyContent: "space-between",
          alignItems: "center",
          mb: 3,
          gap: 4,
        }}
      >
        <Typography variant="h6" sx={{ color: "white" }}>
          {t("community.intro")}
        </Typography>

        <Box sx={{ display: "flex", gap: 2, flexShrink: 0 }}>
          <FormControl sx={{ minWidth: 180 }}>
            <InputLabel sx={{ color: "white" }}>{t("community.sortBy")}</InputLabel>
            <Select
              value={sortBy}
              label={t("community.sortBy")}
              onChange={handleSortChange}
              sx={{
                color: "white",
                "& .MuiOutlinedInput-notchedOutline": {
                  borderColor: "rgba(255, 255, 255, 0.3)",
                },
                "&:hover .MuiOutlinedInput-notchedOutline": {
                  borderColor: "rgba(255, 255, 255, 0.5)",
                },
                "&.Mui-focused .MuiOutlinedInput-notchedOutline": {
                  borderColor: "primary.main",
                },
                "& .MuiSvgIcon-root": {
                  color: "white",
                },
              }}
            >
              <MenuItem value="updated_at">{t("community.recentlyUpdated")}</MenuItem>
              <MenuItem value="likes_count">{t("community.mostLiked")}</MenuItem>
              <MenuItem value="created_at">{t("community.newest")}</MenuItem>
            </Select>
          </FormControl>
          <PageSizeSelect sizes={COLLECTIONS_PAGE_SIZES} value={pageSize} columns={columns} onChange={setPageSize} />
        </Box>
      </Box>

      <Box sx={{ mb: 4 }}>
        {publicCollections.length > 0 ? (
          <CollectionGrid columns={columns}>
            {publicCollections.map((collection: CollectionListItemResponse) => {
              const card = (
                <CollectionItem
                  key={`${collection.id}-${page}-${sortBy}`}
                  collection={collection}
                  onSwitchArea={() => {}}
                  handleOpenModalCollection={() => {}}
                  onCollectionClick={(collection) => {
                    void navigate(`/collections/${collection.id}`, {
                      state: { backTo: `${location.pathname}${location.search}` },
                    });
                  }}
                  isOwner={false}
                  showOwner={true}
                />
              );
              if (!isLeaving(collection)) return card;
              return (
                <Fade
                  key={`${collection.id}-${page}-${sortBy}`}
                  in={!fading}
                  timeout={BLOCKED_FADE_MS}
                  onExited={() => setFaded(true)}
                >
                  <Box data-testid="leaving-collection" aria-hidden={fading} sx={{ display: "flex" }}>
                    {card}
                  </Box>
                </Fade>
              );
            })}
          </CollectionGrid>
        ) : (
          <Box sx={{ width: "100%", textAlign: "center" }}>
            <Typography variant="body1" sx={{ color: "text.secondary" }}>
              {t("community.empty")}
            </Typography>
          </Box>
        )}
      </Box>

      <CollectionsPagination
        totalPages={totalPages}
        page={page}
        onChange={setPage}
      />
    </Box>
  );
}
