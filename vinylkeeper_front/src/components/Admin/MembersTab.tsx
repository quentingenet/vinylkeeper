import { useState } from "react";
import AdminViewToggle from "@components/Admin/AdminViewToggle";
import MembersPanel from "@components/Admin/MembersPanel";
import UserBlocksPanel from "@components/Admin/UserBlocksPanel";
import { useTranslation } from "react-i18next";

type MemberView = "accounts" | "blocks";

/** The accounts, or the blocks between members. */
export default function MembersTab() {
  const { t } = useTranslation("admin");
  const [view, setView] = useState<MemberView>("accounts");

  return (
    <>
      <AdminViewToggle
        label={t("memberViews.shown")}
        value={view}
        onChange={setView}
        views={[
          { value: "accounts", label: t("memberViews.accounts") },
          { value: "blocks", label: t("memberViews.blocks") },
        ]}
      />
      {view === "accounts" ? <MembersPanel /> : <UserBlocksPanel />}
    </>
  );
}
