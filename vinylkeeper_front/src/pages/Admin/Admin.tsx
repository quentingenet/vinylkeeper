import type { ComponentType, SyntheticEvent } from "react";
import { Badge, Box, GlobalStyles, Tab, Tabs, Typography } from "@mui/material";
import { AdminPanelSettings } from "@mui/icons-material";
import { useSearchParams } from "react-router-dom";
import { useUserContext } from "@contexts/UserContext";
import { useModerationStats } from "@hooks/useModerationStats";
import DiscogsUsagePanel from "@components/Admin/DiscogsUsagePanel";
import MembersTab from "@components/Admin/MembersTab";
import ModerationStatsCards from "@components/Admin/ModerationStatsCards";
import ReportsTab from "@components/Admin/ReportsTab";
import SpotRequestsPanel from "@components/Admin/SpotRequestsPanel";
import TopMembersPanel from "@components/Admin/TopMembersPanel";
import { primaryTabsSx } from "@components/UI/tabsStyles";
import { COLLECTIONS_TAB_PARAM } from "@utils/GlobalUrls";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

const TABS = ["spots", "reports", "members", "top", "discogs"] as const;
type AdminTab = (typeof TABS)[number];

const PANELS: Record<AdminTab, ComponentType> = {
  spots: SpotRequestsPanel,
  reports: ReportsTab,
  members: MembersTab,
  top: TopMembersPanel,
  discogs: DiscogsUsagePanel,
};

export default function Admin() {
  const { t } = useTranslation("admin");
  const { currentUser } = useUserContext();
  const isAdmin = currentUser?.is_admin === true;
  const { data: stats, isLoading } = useModerationStats(isAdmin);

  // The tab lives in the URL, as in the settings: back/forward and a reload keep it
  const [searchParams, setSearchParams] = useSearchParams();
  const activeTab = TABS.find((tab) => tab === searchParams.get(COLLECTIONS_TAB_PARAM)) ?? "spots";
  const handleTabChange = (_event: SyntheticEvent, next: AdminTab) => {
    const params = new URLSearchParams(searchParams);
    params.set(COLLECTIONS_TAB_PARAM, next);
    setSearchParams(params);
  };

  if (!isAdmin) {
    return (
      <Box
        sx={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          minHeight: "60vh",
          p: 3,
        }}
      >
        <AdminPanelSettings sx={{ fontSize: 64, color: "primary.main", mb: 2 }} />
        <Typography variant="h4" sx={{ color: "primary.main", mb: 2 }}>
          {t("page.deniedTitle")}
        </Typography>
        <Typography variant="body1" sx={{ color: colors.textLight, textAlign: "center" }}>
          {t("page.deniedText")}
        </Typography>
      </Box>
    );
  }

  const waiting: Partial<Record<AdminTab, number>> = {
    spots: stats?.pending,
    reports: (stats?.place_reports?.open ?? 0) + (stats?.collection_reports?.open ?? 0),
  };
  const Panel = PANELS[activeTab];

  return (
    // The full width whatever the section holds: centred in a flex column, it would shrink to its content
    <Box sx={{ p: { xs: 1, sm: 2, md: 3 }, width: "100%", maxWidth: 1200, boxSizing: "border-box", mx: "auto" }}>
      {/* Short and long sections alike keep the scrollbar, otherwise the page shifts between them */}
      <GlobalStyles styles={{ html: { overflowY: "scroll" } }} />
      <ModerationStatsCards stats={stats} isLoading={isLoading} />

      <Tabs
        value={activeTab}
        onChange={handleTabChange}
        aria-label={t("tabs.label")}
        variant="scrollable"
        scrollButtons="auto"
        allowScrollButtonsMobile
        sx={[primaryTabsSx, { borderBottom: 1, borderColor: "divider", mb: 2 }]}
      >
        {TABS.map((tab) => (
          <Tab
            key={tab}
            value={tab}
            id={`admin-tab-${tab}`}
            aria-controls={`admin-tabpanel-${tab}`}
            label={
              <Badge badgeContent={waiting[tab]} color="error" sx={{ "& .MuiBadge-badge": { right: -12 } }}>
                {t(`tabs.${tab}`)}
              </Badge>
            }
            sx={{ px: 3 }}
          />
        ))}
      </Tabs>

      <Box role="tabpanel" id={`admin-tabpanel-${activeTab}`} aria-labelledby={`admin-tab-${activeTab}`}>
        <Panel />
      </Box>
    </Box>
  );
}
