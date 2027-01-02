import { Alert, Box, CircularProgress, Paper, Typography } from "@mui/material";
import { Album, EmojiEvents, Login, Mic, Place } from "@mui/icons-material";
import { useQuery } from "@tanstack/react-query";
import { adminApiService, type Podium } from "@services/AdminApiService";
import { ADMIN_LIVE_QUERY } from "@components/Admin/adminUtils";
import { queryKeys } from "@utils/queryKeys";
import { formatLocale } from "@utils/i18n";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

const RANKINGS = [
  { key: "logins", Icon: Login },
  { key: "albums", Icon: Album },
  { key: "artists", Icon: Mic },
  { key: "spots", Icon: Place },
] as const;

/** Gold, silver and bronze, by rank */
const STEPS = [
  { color: colors.gold, height: 84 },
  { color: colors.textSecondary, height: 60 },
  { color: colors.copper, height: 42 },
];
/** The winner in the middle: from the left, the second, the first, the third */
const STEP_ORDER = [2, 1, 3];

const ellipsis = { overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" } as const;
const formatCount = (value: number) => new Intl.NumberFormat(formatLocale()).format(value);

function PodiumSteps({ members }: { members: Podium["members"] }) {
  const { t } = useTranslation("admin");
  return (
    // The first three, read in the order of their rank whatever their place on the podium
    <Box
      component="ol"
      sx={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", alignItems: "end", gap: 0.5, m: 0, p: 0, listStyle: "none", minHeight: 136 }}
    >
      {members.slice(0, STEPS.length).map((member, index) => {
        const { color, height } = STEPS[index];
        const score = formatCount(member.score);
        return (
          <Box
            component="li"
            key={member.user_uuid}
            aria-label={t("top.place", { rank: index + 1, name: member.username, score })}
            sx={{ gridRow: 1, gridColumn: STEP_ORDER.indexOf(index + 1) + 1, minWidth: 0, textAlign: "center" }}
          >
            {index === 0 && <EmojiEvents sx={{ color, display: "block", mx: "auto" }} />}
            <Typography variant="body2" title={member.username} sx={{ ...ellipsis, color: colors.textLight }}>
              {member.username}
            </Typography>
            <Box
              sx={{
                height,
                bgcolor: color,
                color: colors.black,
                borderRadius: "4px 4px 0 0",
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <Typography component="span" sx={{ fontWeight: "bold", fontSize: "1.125rem", lineHeight: 1.2 }}>{index + 1}</Typography>
              <Typography component="span" sx={{ fontSize: "0.875rem", lineHeight: 1.2 }}>{score}</Typography>
            </Box>
          </Box>
        );
      })}
    </Box>
  );
}

/** The most active members, a podium per kind of activity. Admins are left out. */
export default function TopMembersPanel() {
  const { t } = useTranslation("admin");
  const top = useQuery({
    queryKey: queryKeys.moderation.topMembers(),
    queryFn: () => adminApiService.getTopMembers(),
    ...ADMIN_LIVE_QUERY,
  });

  if (top.isError) return <Alert severity="error">{t("top.loadError")}</Alert>;
  if (!top.data) {
    return (
      <Box sx={{ display: "flex", justifyContent: "center", p: 4 }}>
        <CircularProgress aria-label={t("top.loading")} />
      </Box>
    );
  }

  return (
    <>
      <Typography variant="body2" sx={{ color: "text.secondary", mb: 2 }}>
        {t("top.description")} {t("top.loginsHint")}
      </Typography>
      <Box sx={{ display: "grid", gridTemplateColumns: { xs: "minmax(0, 1fr)", md: "repeat(2, minmax(0, 1fr))" }, gap: 2 }}>
        {RANKINGS.map(({ key, Icon }) => {
          const { total, members } = top.data[key];
          return (
            <Paper key={key} component="section" aria-labelledby={`top-${key}`} sx={{ bgcolor: colors.surface, color: colors.textLight, p: 2 }}>
              <Box sx={{ display: "flex", alignItems: "center", gap: 1, mb: 1 }}>
                <Icon sx={{ color: "primary.main" }} />
                <Typography id={`top-${key}`} variant="h6" component="h2" sx={{ color: "primary.main", flexGrow: 1 }}>
                  {t(`top.${key}`)}
                </Typography>
                <Typography variant="body2">{t("top.total", { total: formatCount(total) })}</Typography>
              </Box>
              {members.length === 0 ? (
                <Typography variant="body2">{t("top.empty")}</Typography>
              ) : (
                <PodiumSteps members={members} />
              )}
              {members.slice(STEPS.length).map((member, index) => (
                <Box key={member.user_uuid} sx={{ display: "flex", gap: 1, pt: 1 }}>
                  <Typography variant="body2" sx={{ color: "text.secondary" }}>{STEPS.length + index + 1}</Typography>
                  <Typography variant="body2" title={member.username} sx={{ ...ellipsis, flexGrow: 1 }}>{member.username}</Typography>
                  <Typography variant="body2">{formatCount(member.score)}</Typography>
                </Box>
              ))}
            </Paper>
          );
        })}
      </Box>
    </>
  );
}
