import { useState } from "react";
import { Button, Dialog, DialogActions, DialogContent, DialogTitle, TextField, Typography } from "@mui/material";
import { useTranslation } from "react-i18next";

export interface MemberAction {
  kind: "disable" | "delete";
  username: string;
  userUuid: string;
}

interface MemberActionDialogProps {
  action: MemberAction;
  onCancel: () => void;
  onConfirm: (action: MemberAction) => void;
}

/** Confirms that an account is disabled, or deleted once DELETE is typed. */
export default function MemberActionDialog({ action, onCancel, onConfirm }: MemberActionDialogProps) {
  const { t } = useTranslation("admin");
  const [typed, setTyped] = useState("");
  const isDeletion = action.kind === "delete";

  return (
    <Dialog open onClose={onCancel} aria-labelledby="member-action-title">
      <DialogTitle id="member-action-title">{t(`members.${action.kind}Title`, { name: action.username })}</DialogTitle>
      <DialogContent>
        <Typography>{t(`members.${action.kind}Text`)}</Typography>
        {isDeletion && (
          <TextField
            fullWidth
            sx={{ mt: 2 }}
            label={t("settingsUsersVk:danger.confirmLabel")}
            placeholder={t("settingsUsersVk:danger.placeholder")}
            value={typed}
            onChange={(event) => setTyped(event.target.value)}
            autoComplete="off"
            // Shrunk, the label leaves the word to type in sight
            slotProps={{ inputLabel: { shrink: true } }}
          />
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onCancel}>{t("common:actions.cancel")}</Button>
        <Button
          color="error"
          variant="contained"
          disabled={isDeletion && typed !== "DELETE"}
          onClick={() => onConfirm(action)}
        >
          {isDeletion ? t("common:actions.delete") : t("members.disableConfirm")}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
