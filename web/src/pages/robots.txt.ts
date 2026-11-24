import type { APIRoute } from 'astro';
import { absoluteUrl } from '../config';

const LOGO = `#                  ###
#                 #####
#                #######
#               #########
#                #########
#                ##########
#                 ##########
#          #       ##########
#         #####     ###########
#       ##########   ###########
#      ############## ###########
#     ##########  ################
#    ##########      ##############
#   ##########          ############
#  #########               ##########`;

export const GET: APIRoute = () =>
  new Response(`${LOGO}\n\nUser-agent: *\nAllow: /\n\nSitemap: ${absoluteUrl('/sitemap.xml')}\n`, {
    headers: { 'Content-Type': 'text/plain; charset=utf-8' },
  });
