import type { ReactNode } from "react";
import useDetectMobile from "@hooks/useDetectMobile";
import { MEDIA_CARD_WIDTH, MOBILE_CARD_COLUMNS, type GridLayout } from "@components/Collections/collectionGridLayout";
import { CompactCardsContext } from "@components/Collections/compactCards";
import styles from "../../styles/pages/Collection.module.scss";

interface CardGridProps {
  /** From useGridLayout: the rows hold exactly the cards the page size was rounded to */
  layout: GridLayout;
  children: ReactNode;
}

/**
 * The grid of cards of a collection (albums, artists, wishlist). On a phone, MOBILE_CARD_COLUMNS cards
 * per row; with two, the cards are told to be compact.
 */
export default function CardGrid({ layout: { columns, gap }, children }: CardGridProps) {
  const { isMobile } = useDetectMobile();
  const compact = isMobile && MOBILE_CARD_COLUMNS === 2;
  return (
    <CompactCardsContext.Provider value={compact}>
      <div
        className={compact ? `${styles.resultsContainer} ${styles.twoColumns}` : styles.resultsContainer}
        style={compact ? undefined : { gap, maxWidth: columns * MEDIA_CARD_WIDTH + (columns - 1) * gap }}
      >
        {children}
      </div>
    </CompactCardsContext.Provider>
  );
}
