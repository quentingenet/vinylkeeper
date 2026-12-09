import useDetectMobile from "@hooks/useDetectMobile";
import {
  Modal,
  TextField,
  Button,
  Alert,
  Box,
  CircularProgress,
  Typography,
} from "@mui/material";
import { Grid } from "@mui/material";
import { emailValidator } from "@utils/Regex";
import { useEffect, useRef, useState } from "react";
import { userApiService } from "@services/UserApiService";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";

// The API sends one link per address and per minute: once a link is sent the button stays disabled
// as long, even if the popup is closed and opened again (sessionStorage), and a quick double click
// sends only one request
const COOLDOWN_MS = 60_000;
const COOLDOWN_KEY = "vk_forgot_password_until";

const storedCooldown = (): number => {
  const until = Number(sessionStorage.getItem(COOLDOWN_KEY));
  return Number.isFinite(until) && until > Date.now() ? until : 0;
};

type ForgotPasswordProps = {
  openForgotPassword: boolean;
  setOpenForgotPassword: (value: boolean) => void;
  setForgotPassword: (value: boolean) => void;
};

export default function ForgotPasswordModal({
  openForgotPassword,
  setOpenForgotPassword,
  setForgotPassword,
}: ForgotPasswordProps) {
  const { t } = useTranslation("auth");
  const { isMobile } = useDetectMobile();
  const [email, setEmail] = useState("");
  const [emailError, setEmailError] = useState("");
  const [isLoading, setIsLoading] = useState(false);
  const [message, setMessage] = useState("");
  const [messageType, setMessageType] = useState<"success" | "error">(
    "success"
  );
  const sending = useRef(false);
  const [cooldownUntil, setCooldownUntil] = useState<number>(storedCooldown);
  const waiting = cooldownUntil > 0;

  // The button comes back once the minute is over
  useEffect(() => {
    if (!waiting) return;
    const timer = setTimeout(() => setCooldownUntil(0), Math.max(0, cooldownUntil - Date.now()));
    return () => clearTimeout(timer);
  }, [waiting, cooldownUntil]);

  const startCooldown = () => {
    const until = Date.now() + COOLDOWN_MS;
    sessionStorage.setItem(COOLDOWN_KEY, String(until));
    setCooldownUntil(until);
  };

  const handleCloseForgotPassword = () => {
    setOpenForgotPassword(false);
    setForgotPassword(false);
  };

  const handleSubmit = async (e: React.SyntheticEvent) => {
    e.preventDefault();
    if (sending.current || waiting) return;
    if (email.match(emailValidator)) {
      sending.current = true;
      try {
        setIsLoading(true);
        await userApiService.forgotPassword(email.toLowerCase());
        // Same answer whether the account exists or not: nobody can test who has an account
        setMessage(t("forgot.sent"));
        setMessageType("success");
        startCooldown();
      } catch (error: unknown) {
        setMessage(error instanceof Error ? error.message : t("forgot.error"));
        setMessageType("error");
        // Refused because a link left less than a minute ago: the button waits too
        if (error instanceof Error && error.message === t("forgot.tooMany")) startCooldown();
      } finally {
        sending.current = false;
        setIsLoading(false);
      }
    } else {
      setEmailError(t("forgot.invalidEmail"));
    }
  };

  return (
    <Modal
      open={openForgotPassword}
      onClose={handleCloseForgotPassword}
      aria-labelledby="forgot-password-title"
      sx={{
        display: "flex",
        alignItems: isMobile ? "flex-start" : "center",
        justifyContent: "center",
        margin: "auto",
        border: "none",
        height: isMobile ? "100dvh" : "100vh",
      }}
    >
      <Grid
        container
        spacing={2}
        sx={{
          justifyContent: "center",
          bgcolor: colors.textLight,
          borderRadius: "5px",
          width: isMobile ? "90dvw" : "24vw",
          minWidth: isMobile ? "280px" : 350,
          maxWidth: isMobile ? "400px" : 460,
          maxHeight: isMobile ? "80dvh" : "90vh",
          overflowY: "auto",
          boxShadow: 6,
          mt: isMobile ? "10dvh" : 0,
          mb: isMobile ? "5dvh" : 0,
          p: isMobile ? 2 : 4,
          // The fonts of the home page, which opens this popup
          "& .MuiTypography-root, & .MuiInputBase-root, & .MuiFormLabel-root, & .MuiFormHelperText-root, & .MuiAlert-message": {
            fontFamily: "Oswald-Light, sans-serif",
          },
          "& .MuiButton-root": { fontFamily: "Oswald-Regular, sans-serif" },
        }}
      >
        <Box sx={{ width: "100%" }}>
          <Typography
            id="forgot-password-title"
            variant="h6"
            component="h2"
            sx={{ color: colors.slate, textAlign: "center", mb: 1, "&.MuiTypography-root": { fontFamily: "Oswald-Medium, sans-serif" } }}
          >
            {t("forgot.title")}
          </Typography>
          <Typography variant="body2" sx={{ color: colors.slate, textAlign: "center", mb: 2.5 }}>
            {t("forgot.intro")}
          </Typography>
          <TextField
            fullWidth
            label={t("fields.email")}
            type="email"
            variant="outlined"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            error={!!emailError}
            helperText={emailError}
            sx={{ mb: 2 }}
            slotProps={{
              input: {
                style: { textTransform: "lowercase" },
              },
            }}
          />

          <Box
            sx={{
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
            }}
          >
            {/* The buttons of the home page theme are grey at 60% opacity: readable ones on this white popup */}
            <Button
              variant="contained"
              onClick={(e) => { void handleSubmit(e); }}
              disabled={!email || isLoading || waiting}
              sx={{ mb: 1, mx: 0, opacity: 1, "&.Mui-disabled": { opacity: 0.5 } }}
            >
              {isLoading ? <CircularProgress size={24} /> : t("forgot.submit")}
            </Button>

            <Button
              variant="text"
              onClick={handleCloseForgotPassword}
              disabled={isLoading}
              sx={{
                mx: 0,
                opacity: 1,
                color: colors.slate,
                backgroundColor: "transparent",
                border: "none",
                boxShadow: "none",
                textShadow: "none",
                "&:hover": { backgroundColor: "action.hover", color: colors.slate, border: "none" },
              }}
            >
              {t("common:actions.cancel")}
            </Button>
          </Box>

          {message && (
            <Alert severity={messageType} sx={{ mt: 3 }} onClose={() => setMessage("")}>
              {message}
            </Alert>
          )}
        </Box>
      </Grid>
    </Modal>
  );
}
