import { useState } from "react";
import {
  Alert,
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Typography,
} from "@mui/material";
import { useTranslation } from "react-i18next";

export type BlockAction = "block" | "unblock";

interface BlockMemberDialogProps {
  open: boolean;
  action: BlockAction;
  username: string;
  /** Rejects with a message to show in the dialog */
  onConfirm: () => Promise<void>;
  onClose: () => void;
}

const BLOCK_EFFECTS = ["hidden", "likes", "notTold", "unchanged", "undo"] as const;

/**
 * Says what blocking (or unblocking) a member does before the user confirms it. The dialog
 * stays open on a failure, with the reason.
 */
export default function BlockMemberDialog({ open, action, username, onConfirm, onClose }: BlockMemberDialogProps) {
  const { t } = useTranslation("settingsUsersVk");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const titleId = `${action}-member-title`;

  const close = () => {
    if (pending) return;
    setError(null);
    onClose();
  };

  const confirm = async () => {
    setPending(true);
    setError(null);
    try {
      await onConfirm();
    } catch {
      setError(t(`blocking.${action}.failed`));
    } finally {
      setPending(false);
    }
  };

  return (
    <Dialog open={open} onClose={close} aria-labelledby={titleId} maxWidth="xs" fullWidth>
      <DialogTitle id={titleId}>{t(`blocking.${action}.title`, { name: username })}</DialogTitle>
      <DialogContent>
        {action === "block" ? (
          <>
            <Typography sx={{ mb: 1 }}>{t("blocking.block.intro")}</Typography>
            <Box component="ul" sx={{ pl: 2.5, my: 0, "& li": { mb: 1 } }}>
              {BLOCK_EFFECTS.map((effect) => (
                <Typography component="li" variant="body2" key={effect} sx={{ color: "text.secondary" }}>
                  {t(`blocking.block.effects.${effect}`, { name: username })}
                </Typography>
              ))}
            </Box>
          </>
        ) : (
          <Typography>{t("blocking.unblock.text", { name: username })}</Typography>
        )}
        {error && (
          <Alert severity="error" sx={{ mt: 2 }}>
            {error}
          </Alert>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={close} disabled={pending}>
          {t("common:actions.cancel")}
        </Button>
        <Button
          onClick={() => void confirm()}
          color={action === "block" ? "error" : "primary"}
          variant="contained"
          disabled={pending}
        >
          {t(`blocking.${action}.confirm`)}
        </Button>
      </DialogActions>
    </Dialog>
  );
}
