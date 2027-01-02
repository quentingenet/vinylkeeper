import { useState } from "react";
import { Box } from "@mui/material";
import vinylKeeperImg from "@assets/vinylKeeper.svg";
import { buildProxyImageUrl } from "@utils/ImageProxyHelper";
import { fadeInImageStyle, revealImage } from "@utils/ImageFadeIn";
import { colors } from "@styles/colors";
import { useTranslation } from "react-i18next";
import { useCompactCards } from "@components/Collections/compactCards";

export const MOSAIC_COVERS_COUNT = 6;
const MOSAIC_HEIGHT = 220;
// Two cards per row on a phone
const COMPACT_MOSAIC_HEIGHT = 120;
// Cells are ~107×110px; request 2x for sharp covers on high-density screens
const COVER_PROXY_SIZE = 220;
const LARGE_COVER_PROXY_SIZE = 300;

interface CoverMosaicProps {
  images: string[];
  /** As high as its width asks for, with square covers, instead of a fixed height */
  large?: boolean;
}

/** All-or-nothing: the default artwork unless all 6 covers are usable and load. */
export default function CoverMosaic({ images, large = false }: CoverMosaicProps) {
  const [hasBrokenCover, setHasBrokenCover] = useState(false);
  const { t } = useTranslation("collections");
  const compact = useCompactCards();
  const size = large ? { aspectRatio: "3 / 2" } : { height: compact ? COMPACT_MOSAIC_HEIGHT : MOSAIC_HEIGHT };
  const proxySize = large ? LARGE_COVER_PROXY_SIZE : COVER_PROXY_SIZE;

  const covers = images
    .map((src) => buildProxyImageUrl(src, proxySize, proxySize, 80, true))
    .filter((url) => url !== "")
    .slice(0, MOSAIC_COVERS_COUNT);

  if (hasBrokenCover || covers.length < MOSAIC_COVERS_COUNT) {
    return (
      <Box
        component="img"
        src={vinylKeeperImg}
        alt={t("coverAlt")}
        data-testid="cover-mosaic-fallback"
        sx={{
          display: "block",
          width: "100%",
          ...size,
          objectFit: "cover",
          borderTopLeftRadius: 4,
          borderTopRightRadius: 4,
          background: colors.gold,
          opacity: 0.8,
        }}
      />
    );
  }

  return (
    <Box
      data-testid="cover-mosaic"
      sx={{
        display: "grid",
        gridTemplateColumns: "repeat(3, 1fr)",
        gridTemplateRows: "repeat(2, 1fr)",
        width: "100%",
        ...size,
        overflow: "hidden",
        borderTopLeftRadius: 4,
        borderTopRightRadius: 4,
        backgroundColor: "background.default",
      }}
    >
      {covers.map((src, index) => (
        <Box
          // Two albums can share the same cover URL
          key={`${index}-${src}`}
          component="img"
          src={src}
          // Decorative: the card title is the accessible name
          alt=""
          loading="lazy"
          onLoad={revealImage}
          onError={() => setHasBrokenCover(true)}
          sx={{ ...fadeInImageStyle, width: "100%", height: "100%", minHeight: 0, objectFit: "cover", display: "block" }}
        />
      ))}
    </Box>
  );
}
