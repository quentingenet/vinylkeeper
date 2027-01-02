import { Box, Button, Typography } from "@mui/material";
import AddCircleOutlineIcon from "@mui/icons-material/AddCircleOutlineOutlined";
import CloudDownloadOutlinedIcon from "@mui/icons-material/CloudDownloadOutlined";
import DiscogsImportDialog from "@components/Collections/DiscogsImportDialog";
import { useDiscogsImport } from "@hooks/useDiscogsImport";
import { isImportActive } from "@models/IDiscogsImport";
import { fadeIn, fadeInLarge, fadeInLargePair, growItem } from "@utils/Animations";
import CollectionItem from "@components/Collections/CollectionItem";
import CollectionGrid from "@components/Collections/CollectionGrid";
import { largeCollectionsLayout } from "@components/Collections/collectionGridLayout";
import CollectionsPagination from "@components/Collections/CollectionsPagination";
import LoadingCenter from "@components/UI/LoadingCenter";
import { useState, useCallback, useEffect } from "react";
import {
  CollectionResponse,
  CollectionListItemResponse,
} from "@services/CollectionApiService";
import ModalCollection from "@components/Collections/ModalCollection";
import PageSizeSelect from "@components/Collections/PageSizeSelect";
import { COLLECTIONS_PAGE_SIZES, fullRowsPageSize } from "@utils/pageSize";
import { COLLECTIONS_PAGE_SIZE_KEY, usePageSizePreference } from "@hooks/usePageSizePreference";
import { useLastPageWhenEmpty } from "@hooks/useLastPageWhenEmpty";
import { useCollections } from "@hooks/useCollections";
import { useLocation, useNavigate, useSearchParams } from "react-router-dom";
import { EGlobalUrls, COLLECTIONS_PAGE_PARAM } from "@utils/GlobalUrls";
import useDetectMobile from "@hooks/useDetectMobile";
import { useDebounce } from "@hooks/useDebounce";
import { useUrlPage } from "@hooks/useUrlPage";
import { useTranslation } from "react-i18next";

export default function MyCollectionsPanel({ columns }: { columns: number }) {
  const { t } = useTranslation("collections");
  const [modalState, setModalState] = useState({
    isOpen: false,
    isUpdating: false,
    collection: undefined as CollectionResponse | undefined,
    isPublic: false,
  });
  const [pageSize, setPageSize] = usePageSizePreference(COLLECTIONS_PAGE_SIZE_KEY, COLLECTIONS_PAGE_SIZES);
  const itemsPerPage = fullRowsPageSize(pageSize, columns);
  const [page, setPage] = useUrlPage(COLLECTIONS_PAGE_PARAM, itemsPerPage);
  // Starts at the page of the URL: no request for page 1 before it. The page and its size change
  // together: one page number of a size means nothing in another.
  const [requested, setRequested] = useState({ page, itemsPerPage });
  const { isMobile } = useDetectMobile();
  const navigate = useNavigate();
  const location = useLocation();
  // Discogs sends the user back here after the authorization (?discogs=connected, denied...):
  // the import dialog opens again with what happened, and the parameter leaves the URL
  const [searchParams, setSearchParams] = useSearchParams();
  const discogsReturn = searchParams.get("discogs");
  const [connectionOutcome, setConnectionOutcome] = useState<string | null>(discogsReturn);
  const [isImportOpen, setIsImportOpen] = useState(discogsReturn !== null);
  useEffect(() => {
    if (discogsReturn === null) return;
    setConnectionOutcome(discogsReturn);
    setIsImportOpen(true);
    const next = new URLSearchParams(searchParams);
    next.delete("discogs");
    setSearchParams(next, { replace: true });
  }, [discogsReturn, searchParams, setSearchParams]);
  const { latestImport, startImport } = useDiscogsImport();

  // Debounce page changes to avoid too many requests
  useDebounce(
    () => {
      setRequested({ page, itemsPerPage });
    },
    300,
    [page, itemsPerPage]
  );

  const {
    collections,
    totalPages,
    collectionsLoading,
    error,
    isError,
    handleSwitchVisibility,
    refreshCollections,
  } = useCollections(requested.page, requested.itemsPerPage);

  // Deleting the last collection of a page leaves it empty: show the last page that still exists instead
  useLastPageWhenEmpty(requested.page, setPage, collectionsLoading ? undefined : collections.length, totalPages);

  const handleOpenModalCollection = (
    isUpdating: boolean,
    collection?: CollectionResponse
  ) => {
    setModalState({
      isOpen: true,
      isUpdating,
      collection: collection as CollectionResponse | undefined,
      isPublic: false,
    });
  };

  const handleCloseModalCollection = () => {
    setModalState((prev) => ({ ...prev, isOpen: false, isUpdating: false }));
  };

  const handleCollectionClick = (
    collection: CollectionResponse | CollectionListItemResponse
  ) => {
    void navigate(
      EGlobalUrls.COLLECTION_DETAILS.replace(":id", collection.id.toString()),
      { state: { backTo: `${location.pathname}${location.search}` } }
    );
  };

  // Memoize pagination change handler to prevent unnecessary re-renders
  const handlePageChange = useCallback((newPage: number) => {
    setPage(newPage);
  }, [setPage]);

  if (isError) {
    return (
      <Box sx={{ display: "flex", justifyContent: "center", alignItems: "center", minHeight: "200px" }}>
        <Typography color="error">
          {error instanceof Error ? error.message : t("mine.loadError")}
        </Typography>
      </Box>
    );
  }

  if (collectionsLoading) {
    return <LoadingCenter />;
  }

  const large = largeCollectionsLayout(isMobile, columns, collections.length, totalPages);
  const largeFade = large?.columns === 2 ? fadeInLargePair : fadeInLarge;

  const pageSizeSelect = collections.length > 0 && (
    <PageSizeSelect sizes={COLLECTIONS_PAGE_SIZES} value={pageSize} columns={columns} onChange={setPageSize} />
  );

  return (
    <Box sx={{ width: "100%" }}>
      <ModalCollection
        collection={modalState.collection}
        openModal={modalState.isOpen}
        handleClose={handleCloseModalCollection}
        isUpdatingCollection={modalState.isUpdating}
        isPublic={modalState.isPublic}
        setIsPublic={(isPublic) =>
          setModalState((prev) => ({ ...prev, isPublic }))
        }
        onCollectionAdded={refreshCollections}
      />

      <Box
        onClick={() => handleOpenModalCollection(false)}
        sx={{
          display: "flex",
          gap: 1,
          flexDirection: "row",
          justifyContent: "center",
          alignItems: "center",
          cursor: "pointer",
        }}
      >
        <AddCircleOutlineIcon
          fontSize="large"
          sx={{
            color: "primary.main",
            animation: `${growItem} 1s ease infinite`,
          }}
        />
        <Box>
          <Typography variant="h3">{t("mine.create")}</Typography>
          <Typography variant="body1" sx={{ color: "text.secondary", mt: 1 }}>
            {t("mine.shareHint1")}
            <br /> {t("mine.shareHint2")}
          </Typography>
        </Box>
      </Box>

      {/* The import and the page size share a line: side by side in the centre on a phone, otherwise
          the import in the centre and the page size at the right edge */}
      <Box
        sx={{
          display: isMobile ? "flex" : "grid",
          gridTemplateColumns: "1fr auto 1fr",
          justifyContent: "center",
          // The button takes the height of the select next to it
          alignItems: "stretch",
          gap: 1.5,
          mt: 2,
          mb: isMobile && pageSizeSelect ? 2 : 0,
        }}
      >
        <Button
          variant="text"
          size="small"
          startIcon={<CloudDownloadOutlinedIcon fontSize="small" />}
          onClick={() => setIsImportOpen(true)}
          // No vertical padding: on two lines (small phones) it stays as high as the select
          sx={{ minHeight: 44, py: 0, textTransform: "none", gridColumn: 2 }}
        >
          {isImportActive(latestImport) ? t("mine.importRunning") : t("mine.import")}
        </Button>
        {pageSizeSelect && <Box sx={{ gridColumn: 3, justifySelf: "end" }}>{pageSizeSelect}</Box>}
      </Box>
      <DiscogsImportDialog
        open={isImportOpen}
        onClose={() => {
          setIsImportOpen(false);
          setConnectionOutcome(null);
        }}
        latestImport={latestImport}
        onStart={(collectionId, saveCopy, includeWantlist) =>
          startImport.mutate({ collectionId, saveCopy, includeWantlist })
        }
        connectionOutcome={connectionOutcome}
        isStarting={startImport.isPending}
        startError={startImport.error}
      />

      {collections.length > 0 ? (
        <CollectionGrid
          columns={large?.columns ?? columns}
          sx={{
            ...(large && { maxWidth: large.maxWidth, marginX: "auto" }),
            cursor: "pointer",
            transition: "transform 0.2s ease-in-out",
            "&:hover": {
              transform: "scale(1.005)",
            },
          }}
        >
          {collections.map((collection: CollectionListItemResponse) => (
            <Box
              key={collection.id}
              sx={{
                display: "flex",
                // A new collection fades in, and all of them do when their size changes
                animation: `${large ? largeFade : fadeIn} 400ms ease`,
                "@media (prefers-reduced-motion: reduce)": { animation: "none" },
              }}
            >
              <CollectionItem
                collection={collection}
                onSwitchArea={(newIsPublic) => {
                  handleSwitchVisibility(collection.id, newIsPublic);
                }}
                handleOpenModalCollection={(collection) => {
                  handleOpenModalCollection(true, collection as CollectionResponse);
                }}
                onCollectionClick={handleCollectionClick}
                isOwner={true}
                showOwner={false}
                large={large !== null}
              />
            </Box>
          ))}
        </CollectionGrid>
      ) : (
        <Box sx={{ display: "flex", justifyContent: "center", alignItems: "center", marginY: 4, animation: `${fadeIn} 400ms ease` }}>
          <Typography variant="body1" sx={{ color: "text.secondary" }}>
            {t("mine.empty")}
          </Typography>
        </Box>
      )}

      <CollectionsPagination
        totalPages={totalPages}
        page={page}
        onChange={handlePageChange}
      />
    </Box>
  );
}
