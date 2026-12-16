# Troubleshooting

## A page does not open ("Can't open page")

When an address cannot be loaded the tab shows Axion's own "Can't open page" with what went wrong
(the server was not found, refused the connection, did not answer, the secure connection failed,
...), the address and Chromium's error name (`ERR_NAME_NOT_RESOLVED`, `ERR_CONNECTION_REFUSED`, ...).
The tab keeps the address that failed, so Reload and Try Again load it again, Back and Forward work
as usual, and the failed address is not added to the history or the top sites.

A server that never answers (no response, a connection that hangs) used to leave the old page on
screen with a spinner for minutes. Axion now waits `network.navigation_timeout_seconds` (default 30,
Settings › General › "Stop waiting for a page after") and then shows "The server isn't responding".
`0` leaves it to Chromium. A page that has started to arrive is never cut off, however slowly it
loads. Stop and Esc in the address field cancel a load that no server has answered yet and bring
back the previous page's address.

Certificate errors are not shown this way: they keep their own warning and the choice to continue.
