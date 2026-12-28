import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { render, screen, cleanup, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import TracklistAccordion from "../TracklistAccordion";

const tracklist = [
  { position: "", title: "Side One", duration: "" },
  { position: "A1", title: "So What", duration: "9:22" },
  { position: "A2", title: "Freddie Freeloader", duration: "" },
];

beforeEach(() => {
  vi.stubEnv("VITE_SPOTIFY_WEB_URL", "https://open.spotify.com/search");
  vi.stubEnv("VITE_DEEZER_WEB_URL", "https://www.deezer.com/search");
  vi.stubEnv("VITE_YOUTUBE_MUSIC_URL", "https://music.youtube.com/search");
});
afterEach(() => {
  cleanup();
  vi.unstubAllEnvs();
});

describe("TracklistAccordion", () => {
  it("searches the artist and the track on the platform chosen", async () => {
    const user = userEvent.setup();
    render(<TracklistAccordion tracklist={tracklist} artist="Miles Davis" />);
    await user.click(screen.getByRole("button", { name: "Tracklist" }));

    await user.click(screen.getByRole("button", { name: /So What/ }));
    const links = screen.getAllByRole("menuitem").map((row) => row.getAttribute("href"));
    expect(links).toEqual([
      "https://open.spotify.com/search/Miles%20Davis%20So%20What",
      "https://www.deezer.com/search/Miles%20Davis%20So%20What",
      "https://music.youtube.com/search?q=Miles%20Davis%20So%20What",
    ]);

    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: /Freddie Freeloader/ }));
    expect(screen.getByRole("menuitem", { name: /Deezer/ })).toHaveAttribute(
      "href",
      "https://www.deezer.com/search/Miles%20Davis%20Freddie%20Freeloader"
    );
  });

  it("does not offer to play the heading of a side", async () => {
    render(<TracklistAccordion tracklist={tracklist} artist="Miles Davis" />);
    await userEvent.click(screen.getByRole("button", { name: "Tracklist" }));

    expect(screen.getByText("Side One")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Side One/ })).not.toBeInTheDocument();
  });
});
