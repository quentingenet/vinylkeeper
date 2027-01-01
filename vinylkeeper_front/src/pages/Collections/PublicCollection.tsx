import { useState } from "react";
import { Link as RouterLink, useParams } from "react-router-dom";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Box, Button, ButtonBase, Chip, Fade, Tab, Tabs, Typography } from "@mui/material";
import FavoriteIcon from "@mui/icons-material/Favorite";
import LockOutlinedIcon from "@mui/icons-material/LockOutlined";
import { collectionApiService } from "@services/CollectionApiService";
import type { SharedCollectionResponse, SharedItem, SharedItemsKind, SharedItemsResponse } from "@models/Collection";
import CollectionsPagination from "@components/Collections/CollectionsPagination";
import CollectionUnavailable from "@components/Collections/CollectionUnavailable";
import JoinVinylKeeperDialog from "@components/Atlas/JoinVinylKeeperDialog";
import PublicPage from "@components/Layout/PublicPage";
import DiscogsAttribution from "@components/UI/DiscogsAttribution";
import LoadingCenter from "@components/UI/LoadingCenter";
import { primaryTabsSx } from "@components/UI/tabsStyles";
import { usePageMeta } from "@hooks/usePageMeta";
import { fadeInImageStyle, revealImage } from "@utils/ImageFadeIn";
import { buildProxyImageUrl } from "@utils/ImageProxyHelper";
import { EGlobalUrls, registerUrl, sharedCollectionUrl } from "@utils/GlobalUrls";
import { parseShareToken, retryCollection, unavailableReason } from "@utils/collectionAvailability";
import { queryKeys } from "@utils/queryKeys";
import { shortUsername } from "@utils/GlobalUtils";
import { useTranslation } from "react-i18next";

const DISCOGS_URL = "https://www.discogs.com";
// The footer of a public page is fixed: the end of the page must clear it
const FOOTER_ROOM = 10;
// Items of a page of the API
const ITEMS_PER_PAGE = 10;
// Two lines, whatever the title: every tile has the same height
const tileTitleSx = { mt: 0.5, lineHeight: 1.4, minHeight: "2.8em" };

const TAB_FADE_MS = 400;
// A grid, not a wrapping row: every cover on its line, the last row included
const tileGridSx = {
  display: "grid",
  gridTemplateColumns: { xs: "repeat(2, minmax(0, 1fr))", sm: "repeat(3, minmax(0, 1fr))", md: "repeat(5, minmax(0, 1fr))" },
  gap: 2,
};

// label and emptyText: translation keys; noun: what the counts are made of
const TABS: { kind: SharedItemsKind; label: string; noun: "record" | "artist"; emptyText: string }[] = [
  { kind: "records", label: "collections:tabs.albums", noun: "record", emptyText: "collections:shared.emptyRecords" },
  { kind: "artists", label: "collections:tabs.artists", noun: "artist", emptyText: "collections:details.noArtists" },
  { kind: "wishlist", label: "collections:tabs.wishlist", noun: "record", emptyText: "collections:shared.emptyWishlist" },
];


function ItemTile({ item, onClick }: { item: SharedItem; onClick: () => void }) {
  const { t } = useTranslation("collections");
  const title = item.title ?? t("shared.unknown");
  const cover = item.image_url ? buildProxyImageUrl(item.image_url, 240, 240, 80, true) || item.image_url : null;

  return (
    <ButtonBase
      onClick={onClick}
      aria-label={title}
      // A button centers its content: a one line title must not push the cover down
      sx={{ display: "flex", flexDirection: "column", justifyContent: "flex-start", alignItems: "stretch", textAlign: "left" }}
    >
      <Box
        component="img"
        key={cover}
        src={cover ?? "/images/vinylKeeper.svg"}
        alt=""
        loading="lazy"
        onLoad={revealImage}
        sx={{
          ...fadeInImageStyle,
          display: "block",
          width: "100%",
          aspectRatio: "1",
          objectFit: "cover",
          borderRadius: 1,
          backgroundColor: "background.paper",
        }}
      />
      <Typography
        variant="caption"
        component="p"
        sx={{
          ...tileTitleSx,
          color: "text.secondary",
          overflow: "hidden",
          display: "-webkit-box",
          WebkitLineClamp: 2,
          WebkitBoxOrient: "vertical",
        }}
      >
        {title}
      </Typography>
    </ButtonBase>
  );
}

/** Keeps the place of a tile on a page that is not full, so that the pages all have the same height. */
function EmptyTile() {
  return (
    <Box data-testid="empty-tile" aria-hidden sx={{ visibility: "hidden" }}>
      <Box sx={{ aspectRatio: "1" }} />
      <Typography variant="caption" component="p" sx={tileTitleSx} />
    </Box>
  );
}

interface InvitationProps {
  hiddenCount: number;
  noun: "record" | "artist";
  /** Too small to page through: the invitation is to the other collections */
  isSmall: boolean;
  /** On the pages before the last one: its place stays, so that the pages keep the same height */
  isReserved: boolean;
  onJoin: () => void;
}

/** At the end of what a visitor can see, not before: the pages come first. */
function Invitation({ hiddenCount, noun, isSmall, isReserved, onJoin }: InvitationProps) {
  const { t } = useTranslation("collections");
  return (
    <Box
      aria-hidden={isReserved}
      sx={{
        visibility: isReserved ? "hidden" : "visible",
        mt: 4,
        p: 3,
        borderRadius: 1,
        textAlign: "center",
        backgroundColor: "background.paper",
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        gap: 1.5,
      }}
    >
      <LockOutlinedIcon sx={{ color: "primary.main" }} />
      <Typography variant="body1">
        {isSmall
          ? t("shared.joinEvery")
          : t(`shared.more.${noun}`, { count: hiddenCount })}
      </Typography>
      <Button variant="contained" onClick={onJoin} disabled={isReserved}>
        {isSmall ? t("shared.join") : t("shared.seeWhole")}
      </Button>
    </Box>
  );
}

interface SharedListProps {
  kind: SharedItemsKind;
  noun: "record" | "artist";
  emptyText: string;
  list: SharedItemsResponse;
  onPageChange: (page: number) => void;
  onJoin: () => void;
}

function SharedList({ kind, noun, emptyText, list, onPageChange, onJoin }: SharedListProps) {
  const { t } = useTranslation("collections");
  const isLastPage = list.page >= list.total_pages;
  // A single page has no other page to match: no empty places under a small collection
  const emptyTiles = list.total_pages > 1 ? Math.max(0, ITEMS_PER_PAGE - list.items.length) : 0;

  return (
    <>
      {list.items.length > 0 ? (
        <Box sx={tileGridSx}>
          {list.items.map((item, index) => (
            <ItemTile key={`${item.title}-${index}`} item={item} onClick={onJoin} />
          ))}
          {Array.from({ length: emptyTiles }, (_, index) => (
            <EmptyTile key={index} />
          ))}
        </Box>
      ) : (
        <Typography variant="body1" sx={{ color: "text.secondary", textAlign: "center", my: 4 }}>
          {t(emptyText)}
        </Typography>
      )}

      <CollectionsPagination totalPages={list.total_pages} page={list.page} onChange={onPageChange} />

      {/* The wishlist has no limit: nothing to invite to on it, its place stays like on the other pages */}
      <Invitation
        hiddenCount={list.total_count - list.visible_count}
        noun={noun}
        isSmall={list.total_pages <= 1}
        isReserved={!isLastPage || kind === "wishlist"}
        onJoin={onJoin}
      />
    </>
  );
}

interface SharedCollectionProps {
  collection: SharedCollectionResponse;
  kind: SharedItemsKind;
  list: SharedItemsResponse | undefined;
  onTabChange: (kind: SharedItemsKind) => void;
  onPageChange: (page: number) => void;
  onJoin: () => void;
}

function SharedCollection({ collection, kind, list, onTabChange, onPageChange, onJoin }: SharedCollectionProps) {
  const { t } = useTranslation("collections");
  const tab = TABS.find((candidate) => candidate.kind === kind) ?? TABS[0];

  return (
    <Box
      component="main"
      sx={{ flexGrow: 1, width: "100%", maxWidth: 1000, mx: "auto", boxSizing: "border-box", px: 2, pt: 3, pb: FOOTER_ROOM }}
    >
      <Typography variant="h4" component="h1" sx={{ color: "primary.main", overflowWrap: "anywhere" }}>
        {collection.name}
      </Typography>
      {collection.owner_username && (
        <Typography variant="body1" sx={{ color: "text.secondary" }}>
          {t("shared.by", { name: shortUsername(collection.owner_username) })}
        </Typography>
      )}
      {collection.description && (
        <Typography variant="body1" sx={{ mt: 1, overflowWrap: "anywhere" }}>
          {collection.description}
        </Typography>
      )}
      <Box sx={{ display: "flex", flexWrap: "wrap", gap: 1, my: 2 }}>
        <Chip variant="outlined" size="small" label={t("counts.records", { count: collection.records_count })} />
        {collection.artists_count > 0 && (
          <Chip variant="outlined" size="small" label={t("counts.artists", { count: collection.artists_count })} />
        )}
        <Chip
          variant="outlined"
          size="small"
          icon={<FavoriteIcon />}
          label={t("counts.likes", { count: collection.likes_count })}
          onClick={onJoin}
        />
      </Box>

      <Box sx={{ borderBottom: 1, borderColor: "divider", mb: 2 }}>
        <Tabs
          value={kind}
          onChange={(_event, value: SharedItemsKind) => onTabChange(value)}
          aria-label={t("shared.tabsLabel")}
          variant="fullWidth"
          sx={primaryTabsSx}
        >
          {TABS.map(({ kind: value, label }) => (
            <Tab key={value} value={value} label={t(label)} />
          ))}
        </Tabs>
      </Box>

      {/* key: a new tab fades in. Its place is kept while it loads: nothing below the tabs moves */}
      <Fade in key={kind} timeout={TAB_FADE_MS}>
        <Box role="tabpanel">
          {list ? (
            <SharedList
              kind={kind}
              noun={tab.noun}
              emptyText={tab.emptyText}
              list={list}
              onPageChange={onPageChange}
              onJoin={onJoin}
            />
          ) : (
            <Box sx={tileGridSx}>
              {Array.from({ length: ITEMS_PER_PAGE }, (_, index) => (
                <EmptyTile key={index} />
              ))}
            </Box>
          )}
        </Box>
      </Fade>

      <Box sx={{ mt: 2, textAlign: "center" }}>
        <DiscogsAttribution href={DISCOGS_URL} />
      </Box>
    </Box>
  );
}

/** A public collection for someone who has its link and no session: a taste, then an invitation. */
export default function PublicCollection() {
  const { token } = useParams<{ token: string }>();
  const { t } = useTranslation("collections");
  const shareToken = parseShareToken(token);
  const [isJoinOpen, setIsJoinOpen] = useState(false);
  const [kind, setKind] = useState<SharedItemsKind>("records");
  const [page, setPage] = useState(1);
  const nextPath = shareToken ? sharedCollectionUrl(shareToken) : undefined;

  // A collection made private must not stay on screen from the cache
  const noCache = { staleTime: 0, gcTime: 0 };

  const collection = useQuery({
    queryKey: queryKeys.collections.shared(shareToken ?? ""),
    queryFn: () => collectionApiService.getSharedCollection(shareToken ?? ""),
    enabled: shareToken !== null,
    retry: retryCollection,
    ...noCache,
  });

  const items = useQuery({
    queryKey: queryKeys.collections.sharedItems(shareToken ?? "", kind, page),
    queryFn: () => collectionApiService.getSharedItems(shareToken ?? "", kind, page),
    enabled: collection.isSuccess,
    retry: retryCollection,
    // The current page stays on screen while the next one loads, never the list of another tab
    placeholderData: (previous, previousQuery) => (previousQuery?.queryKey[2] === kind ? keepPreviousData(previous) : undefined),
    ...noCache,
  });

  const data = collection.data;
  usePageMeta({
    title: data ? t("shared.metaTitle", { name: data.name }) : t("shared.metaTitleDefault"),
    description: data
      ? t("shared.metaDescription", { owner: data.owner_username ?? t("shared.thisDigger"), count: data.records_count })
      : undefined,
    // Shared by link, not published: members made these public for other collectors
    noIndex: true,
  });

  const error = collection.error ?? items.error;
  const reason = shareToken === null ? "gone" : error ? unavailableReason(error) : null;

  return (
    <PublicPage nextPath={nextPath}>
      {collection.isLoading ? (
        <LoadingCenter />
      ) : reason ? (
        <CollectionUnavailable reason={reason}>
          {reason === "error" ? (
            <Button variant="contained" onClick={() => void Promise.all([collection.refetch(), items.refetch()])}>
              {t("common:actions.retry")}
            </Button>
          ) : (
            <>
              <Button component={RouterLink} to={EGlobalUrls.ATLAS} variant="text">
                {t("shared.exploreAtlas")}
              </Button>
              <Button component={RouterLink} to={registerUrl()} rel="nofollow" variant="contained">
                {t("shared.join")}
              </Button>
            </>
          )}
        </CollectionUnavailable>
      ) : data ? (
        <SharedCollection
          collection={data}
          kind={kind}
          list={items.data}
          onTabChange={(nextKind) => {
            setKind(nextKind);
            setPage(1);
          }}
          onPageChange={(nextPage) => {
            setPage(nextPage);
            window.scrollTo({ top: 0 });
          }}
          onJoin={() => setIsJoinOpen(true)}
        />
      ) : null}
      <JoinVinylKeeperDialog
        open={isJoinOpen}
        onClose={() => setIsJoinOpen(false)}
        title={t("shared.joinTitle")}
        nextPath={nextPath}
      />
    </PublicPage>
  );
}
