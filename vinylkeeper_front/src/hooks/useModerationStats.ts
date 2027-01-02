import { useQuery } from "@tanstack/react-query";
import { adminApiService } from "@services/AdminApiService";
import { ADMIN_LIVE_QUERY } from "@components/Admin/adminUtils";
import { queryKeys } from "@utils/queryKeys";

/** The counts of the admin page: suggested spots and members' reports */
export const useModerationStats = (enabled = true) =>
  useQuery({
    queryKey: queryKeys.moderation.stats(),
    queryFn: () => adminApiService.getModerationStats(),
    enabled,
    ...ADMIN_LIVE_QUERY,
  });
