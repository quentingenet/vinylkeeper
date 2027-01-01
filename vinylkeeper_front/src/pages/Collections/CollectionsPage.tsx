import { Box, Tabs, Tab } from "@mui/material";
import { useSearchParams } from "react-router-dom";
import { useDocumentTitle } from "@hooks/useDocumentTitle";
import { useGridLayout } from "@hooks/useGridLayout";
import { deleteUrlPage } from "@hooks/useUrlPage";
import MyCollectionsPanel from "@components/Collections/MyCollectionsPanel";
import CommunityCollectionsPanel from "@components/Collections/CommunityCollectionsPanel";
import { COLLECTION_GRID_MAX_WIDTH, collectionsGridLayout } from "@components/Collections/collectionGridLayout";
import { primaryTabsSx } from "@components/UI/tabsStyles";
import {
  COLLECTIONS_TAB_PARAM,
  COMMUNITY_TAB_VALUE,
  COLLECTIONS_PAGE_PARAM,
  COMMUNITY_SORT_PARAM,
} from "@utils/GlobalUrls";
import { useTranslation } from "react-i18next";

type CollectionsTab = "mine" | "community";

const TAB_IDS: Record<CollectionsTab, { tab: string; panel: string }> = {
  mine: { tab: "collections-tab-mine", panel: "collections-tabpanel-mine" },
  community: {
    tab: "collections-tab-community",
    panel: "collections-tabpanel-community",
  },
};

/** The active tab lives in the URL so back/forward navigation and shared links work. */
export default function CollectionsPage() {
  const { t } = useTranslation("collections");
  const [searchParams, setSearchParams] = useSearchParams();
  const { rulerRef, layout } = useGridLayout(collectionsGridLayout);

  const activeTab: CollectionsTab =
    searchParams.get(COLLECTIONS_TAB_PARAM) === COMMUNITY_TAB_VALUE
      ? "community"
      : "mine";

  useDocumentTitle(
    activeTab === "community" ? t("page.communityTitle") : null
  );

  const handleTabChange = (
    _event: React.SyntheticEvent,
    newTab: CollectionsTab
  ) => {
    if (newTab === activeTab) return;
    const nextParams = new URLSearchParams(searchParams);
    if (newTab === "community") {
      nextParams.set(COLLECTIONS_TAB_PARAM, COMMUNITY_TAB_VALUE);
    } else {
      nextParams.delete(COLLECTIONS_TAB_PARAM);
    }
    // The page and sort belong to the tab left
    deleteUrlPage(nextParams, COLLECTIONS_PAGE_PARAM);
    nextParams.delete(COMMUNITY_SORT_PARAM);
    setSearchParams(nextParams);
  };

  return (
    <Box sx={{ width: "100%", maxWidth: COLLECTION_GRID_MAX_WIDTH, mx: "auto" }}>
      <div ref={rulerRef} aria-hidden />
      <Box sx={{ borderBottom: 1, borderColor: "divider", mb: 4 }}>
        <Tabs
          value={activeTab}
          onChange={handleTabChange}
          aria-label={t("page.tabsLabel")}
          variant="fullWidth"
          sx={[
            primaryTabsSx,
            (theme) => ({
              "& .MuiTab-root": {
                fontSize: theme.typography.h3.fontSize,
                fontWeight: theme.typography.h3.fontWeight,
              },
            }),
          ]}
        >
          <Tab
            label={t("page.mine")}
            value="mine"
            id={TAB_IDS.mine.tab}
            aria-controls={TAB_IDS.mine.panel}
          />
          <Tab
            label={t("page.community")}
            value="community"
            id={TAB_IDS.community.tab}
            aria-controls={TAB_IDS.community.panel}
          />
        </Tabs>
      </Box>

      <Box
        role="tabpanel"
        id={TAB_IDS[activeTab].panel}
        aria-labelledby={TAB_IDS[activeTab].tab}
        sx={{ display: "flex", flexDirection: "column", alignItems: "center" }}
      >
        {/* Measured before the first paint: the page size of the lists depends on the cards per row */}
        {layout &&
          (activeTab === "community" ? (
            <CommunityCollectionsPanel columns={layout.columns} />
          ) : (
            <MyCollectionsPanel columns={layout.columns} />
          ))}
      </Box>
    </Box>
  );
}
