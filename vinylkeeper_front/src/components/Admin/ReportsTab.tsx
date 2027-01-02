import { useState } from "react";
import AdminViewToggle from "@components/Admin/AdminViewToggle";
import CollectionReportsPanel from "@components/Admin/CollectionReportsPanel";
import PlaceReportsPanel from "@components/Admin/PlaceReportsPanel";
import { useModerationStats } from "@hooks/useModerationStats";
import { useTranslation } from "react-i18next";

type ReportKind = "places" | "collections";

/** The reports of members, one kind at a time. Opens on the collections when only they have open reports. */
export default function ReportsTab() {
  const { t } = useTranslation("admin");
  const { data: stats } = useModerationStats();
  const places = stats?.place_reports?.open ?? 0;
  const collections = stats?.collection_reports?.open ?? 0;
  const [chosen, setChosen] = useState<ReportKind | null>(null);
  const kind = chosen ?? (places === 0 && collections > 0 ? "collections" : "places");

  return (
    <>
      <AdminViewToggle
        label={t("reportKinds.shown")}
        value={kind}
        onChange={setChosen}
        views={[
          { value: "places", label: t("reportKinds.places", { count: places }) },
          { value: "collections", label: t("reportKinds.collections", { count: collections }) },
        ]}
      />
      {kind === "places" ? <PlaceReportsPanel /> : <CollectionReportsPanel />}
    </>
  );
}
